
### Install

Linux: `curl -fsSL https://browai.okymi.org/install.sh | sh`

Windows, in PowerShell: `irm https://browai.okymi.org/install.ps1 | iex`

Or take a file from below:

| System | File |
|---|---|
| Ubuntu 24.04 and later, Debian 13 and later | `browai_…_amd64.deb` |
| Arch Linux | `browai-…-x86_64.pkg.tar.zst` |
| Other Linux systems with WebKitGTK 4.1 | `browai-…-linux-x86_64.tar.gz` |
| Windows 11 | `Browai-…-windows-x64-setup.exe`, or the zip to unpack |

`SHA256SUMS` has the checksums. Each file was built from this tag on GitHub, which you can check with `gh attestation verify <file> --repo Okymi-X/browai`. The programs for Windows are not signed, so SmartScreen may ask before it starts the installer.
