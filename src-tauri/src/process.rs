#[cfg(windows)]
pub fn hide_window(command: &mut tokio::process::Command) {
    use std::os::windows::process::CommandExt;
    command.as_std_mut().creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
pub fn hide_window(_command: &mut tokio::process::Command) {}
