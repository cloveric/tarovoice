/// Display languages the user prefers, most preferred first, as BCP 47 tags such as `ja-JP`.
/// Empty when the platform cannot tell.
pub fn system_ui_languages() -> Vec<String> {
    #[cfg(windows)]
    {
        use windows::core::PWSTR;
        use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};

        let mut count = 0u32;
        let mut len = 0u32;
        unsafe {
            if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, PWSTR::null(), &mut len).is_err()
                || len == 0
            {
                return Vec::new();
            }
            let mut buf = vec![0u16; len as usize];
            if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, PWSTR(buf.as_mut_ptr()), &mut len)
                .is_err()
            {
                return Vec::new();
            }
            split_multi_sz(&buf)
        }
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// The name this computer has in the network settings.
pub fn computer_name() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::core::PWSTR;
        use windows::Win32::System::SystemInformation::{ComputerNamePhysicalDnsHostname, GetComputerNameExW};

        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        unsafe { GetComputerNameExW(ComputerNamePhysicalDnsHostname, PWSTR(name.as_mut_ptr()), &mut len) }.ok()?;
        Some(String::from_utf16_lossy(&name[..len as usize])).filter(|name| !name.is_empty())
    }
    #[cfg(not(windows))]
    None
}

/// Splits a double-NUL-terminated list of UTF-16 strings.
#[cfg(any(windows, test))]
fn split_multi_sz(buf: &[u16]) -> Vec<String> {
    buf.split(|&c| c == 0)
        .take_while(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::split_multi_sz;

    #[test]
    fn multi_sz_lists_stop_at_the_double_nul() {
        let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        assert_eq!(split_multi_sz(&wide("ja-JP\0en-US\0\0junk")), ["ja-JP", "en-US"]);
        assert!(split_multi_sz(&wide("\0\0")).is_empty());
        assert!(split_multi_sz(&[]).is_empty());
    }
}
