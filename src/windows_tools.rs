use crate::settings::Source;
use anyhow::{Context, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{ffi::OsStr, os::windows::ffi::OsStrExt, path::Path, ptr};
use windows_sys::Win32::{
  Foundation::{CloseHandle, LocalFree, WAIT_OBJECT_0},
  Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, HBITMAP, ReleaseDC,
  },
  Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
  },
  Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
  },
  System::Threading::{GetExitCodeProcess, WaitForSingleObject},
  UI::{
    Shell::{
      ExtractIconExW, IsUserAnAdmin, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
      ShellExecuteExW,
    },
    WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO, MB_OK, MessageBoxW, SW_HIDE},
  },
};

fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
  value
    .as_ref()
    .encode_wide()
    .chain(std::iter::once(0))
    .collect()
}

pub fn protect(value: &str) -> anyhow::Result<String> {
  Ok(STANDARD.encode(crypt(value.as_bytes(), true)?))
}

pub fn unprotect(value: &str) -> anyhow::Result<String> {
  Ok(String::from_utf8(crypt(&STANDARD.decode(value)?, false)?)?)
}

fn crypt(data: &[u8], protect: bool) -> anyhow::Result<Vec<u8>> {
  let input = CRYPT_INTEGER_BLOB {
    cbData: u32::try_from(data.len())?,
    pbData: data.as_ptr().cast_mut(),
  };
  let mut output = CRYPT_INTEGER_BLOB::default();
  // DPAPI allocates the output with LocalAlloc and reads only the input blob.
  let success = unsafe {
    if protect {
      CryptProtectData(
        &input,
        ptr::null(),
        ptr::null(),
        ptr::null(),
        ptr::null(),
        CRYPTPROTECT_UI_FORBIDDEN,
        &mut output,
      )
    } else {
      CryptUnprotectData(
        &input,
        ptr::null_mut(),
        ptr::null(),
        ptr::null(),
        ptr::null(),
        CRYPTPROTECT_UI_FORBIDDEN,
        &mut output,
      )
    }
  };
  ensure!(
    success != 0 && !output.pbData.is_null(),
    "Windows could not access the saved credential"
  );
  let result =
    unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
  unsafe { LocalFree(output.pbData.cast()) };
  Ok(result)
}

pub fn confirm_reveal(hwnd: isize) -> anyhow::Result<bool> {
  let executable = wide(std::env::current_exe()?);
  let verb = wide("runas");
  let args = wide("--confirm-token-reveal");
  let mut request = SHELLEXECUTEINFOW {
    cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
    fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
    hwnd: hwnd as _,
    lpFile: executable.as_ptr(),
    lpVerb: verb.as_ptr(),
    lpParameters: args.as_ptr(),
    nShow: SW_HIDE,
    ..Default::default()
  };
  if unsafe { ShellExecuteExW(&mut request) } == 0 || request.hProcess.is_null() {
    return Ok(false);
  }
  let mut code = 1;
  // The elevated helper never receives the token. Its exit status confirms Windows approved it.
  let approved = unsafe {
    WaitForSingleObject(request.hProcess, 120_000) == WAIT_OBJECT_0
      && GetExitCodeProcess(request.hProcess, &mut code) != 0
      && code == 0
  };
  unsafe { CloseHandle(request.hProcess) };
  Ok(approved)
}

pub fn confirm_elevated_process() -> anyhow::Result<()> {
  ensure!(
    unsafe { IsUserAnAdmin() } != 0,
    "Windows administrator authorization is required"
  );
  Ok(())
}

pub fn show_token(hwnd: isize, token: &str) {
  let title = wide("Cinephile · TMDB");
  let text = wide(token);
  unsafe { MessageBoxW(hwnd as _, text.as_ptr(), title.as_ptr(), MB_OK) };
}

pub fn volumes(sources: &[Source]) -> Vec<crate::storage::Volume> {
  use std::collections::BTreeMap;
  let mut volumes = BTreeMap::new();
  for source in sources {
    let path = wide(source.path.to_string_lossy().replace('/', "\\"));
    let mut mount = [0u16; 1024];
    if unsafe { GetVolumePathNameW(path.as_ptr(), mount.as_mut_ptr(), mount.len() as u32) } == 0 {
      continue;
    }
    let label =
      String::from_utf16_lossy(&mount[..mount.iter().position(|c| *c == 0).unwrap_or(mount.len())]);
    let mut guid = [0u16; 128];
    let id = if unsafe {
      GetVolumeNameForVolumeMountPointW(mount.as_ptr(), guid.as_mut_ptr(), guid.len() as u32)
    } != 0
    {
      String::from_utf16_lossy(&guid[..guid.iter().position(|c| *c == 0).unwrap_or(guid.len())])
    } else {
      label.to_lowercase()
    };
    if volumes.contains_key(&id) {
      continue;
    }
    let (mut total, mut free) = (0, 0);
    if unsafe { GetDiskFreeSpaceExW(mount.as_ptr(), ptr::null_mut(), &mut total, &mut free) } != 0
      && total > 0
    {
      volumes.insert(
        id,
        crate::storage::Volume {
          label: label.trim_end_matches('\\').to_owned(),
          total,
          used: total.saturating_sub(free),
        },
      );
    }
  }
  let mut result = volumes.into_values().collect::<Vec<_>>();
  result.sort_by(|a, b| a.label.cmp(&b.label));
  result
}

pub fn application_icon(path: &Path) -> anyhow::Result<Vec<u8>> {
  let path = wide(path);
  let mut icon = ptr::null_mut();
  ensure!(
    unsafe { ExtractIconExW(path.as_ptr(), 0, &mut icon, ptr::null_mut(), 1) } == 1
      && !icon.is_null(),
    "No application icon"
  );
  let mut info = ICONINFO::default();
  let read = unsafe { GetIconInfo(icon, &mut info) };
  unsafe { DestroyIcon(icon) };
  ensure!(read != 0, "Could not read application icon");
  let data = read_bitmaps(info.hbmColor, info.hbmMask);
  for bitmap in [info.hbmColor, info.hbmMask] {
    if !bitmap.is_null() {
      unsafe { DeleteObject(bitmap) };
    }
  }
  data
}

fn read_bitmaps(color: HBITMAP, mask: HBITMAP) -> anyhow::Result<Vec<u8>> {
  let mut attributes = BITMAP::default();
  ensure!(
    !color.is_null()
      && unsafe {
        GetObjectW(
          color,
          std::mem::size_of::<BITMAP>() as i32,
          (&mut attributes as *mut BITMAP).cast(),
        )
      } > 0,
    "The application icon has no color bitmap"
  );
  let (width, height) = (attributes.bmWidth, attributes.bmHeight);
  ensure!(
    (1..=256).contains(&width) && (1..=256).contains(&height),
    "Unexpected icon dimensions"
  );
  let dc = unsafe { GetDC(ptr::null_mut()) };
  ensure!(!dc.is_null(), "Could not open the Windows display context");
  let read = |bitmap| {
    let mut info = BITMAPINFO {
      bmiHeader: BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..Default::default()
      },
      ..Default::default()
    };
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let lines = unsafe {
      GetDIBits(
        dc,
        bitmap,
        0,
        height as u32,
        pixels.as_mut_ptr().cast(),
        &mut info,
        DIB_RGB_COLORS,
      )
    };
    (lines == height).then_some(pixels)
  };
  let color = read(color);
  let mask = if color
    .as_ref()
    .is_some_and(|data| data.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0))
    && !mask.is_null()
  {
    read(mask)
  } else {
    None
  };
  unsafe { ReleaseDC(ptr::null_mut(), dc) };
  let mut pixels = color.context("Could not read application icon pixels")?;
  for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
    pixel.swap(0, 2);
    if let Some(mask) = &mask {
      pixel[3] = if mask[index * 4] == 0 { 255 } else { 0 };
    }
  }
  let mut output = Vec::new();
  {
    let mut png = png::Encoder::new(&mut output, width as u32, height as u32);
    png.set_color(png::ColorType::Rgba);
    png.write_header()?.write_image_data(&pixels)?;
  }
  Ok(output)
}
