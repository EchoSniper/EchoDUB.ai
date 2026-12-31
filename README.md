# Echo_DUB 2.0 for Windows x64

[Download the Windows package](https://github.com/EchoSniper/EchoDUB.ai/archive/refs/heads/windows-v2.0.0.zip) · [Rust source and setup guide](https://github.com/EchoSniper/EchoDUB.ai/tree/main) · [CPU test results](https://github.com/EchoSniper/EchoDUB.ai/blob/main/Testing.md)

1. Extract the downloaded GitHub ZIP into a new folder.
2. Double-click **Unpack-Echo_DUB.cmd** from the extracted folder. It joins the 14 parts, verifies the SHA-256 checksum and extracts the player. This step runs offline and leaves the original ZIP beside the player.
3. Open **Echo_DUB-2.0** and run **Echo_DUB.exe**. Keep the native folder beside the executable.

You can also use 7-Zip to open the .001 file with all the other parts in the same folder. On macOS or Linux, join the parts with the following command from the extracted directory.

```sh
cat parts/*.zip.0?? > Echo_DUB-2.0-Rust-Windows-x64.zip
sha256sum -c Echo_DUB-2.0-Rust-Windows-x64.zip.sha256
```

The checksum applies to the reconstructed Windows ZIP. GitHub generates the outer archive separately. The Windows build is unsigned. Tests used the Linux CPU engine. Windows desktop and GPU performance still need on-device validation.
