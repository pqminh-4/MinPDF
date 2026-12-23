# MinPDF Studio — 100% Pure Rust Native PDF Workstation

> Trình đọc, chú thích, bảo mật và chỉnh sửa PDF hiệu năng cao xây dựng hoàn toàn bằng **Rust + Iced 0.14 (`wgpu` DX12 DirectComposition) + Google PDFium C++ + `minpdf-core`**, sử dụng hệ thiết kế **MinDesign Pro Workstation** (Windows 11 Acrylic / Xuyên thấu 0-Blur / OpticalLite). Không .NET, không WebView2, đóng gói 1 tệp cài đặt **Solid Zstd-19 SFX**.

---

## Kiến Trúc Workspace Thống Nhất

```text
MinPDF/
├── Cargo.toml                  # Workspace Rust duy nhất (5 crate MinPDF + 2 crate MinDesign)
├── crates/
│   ├── assets/                 # Biểu tượng (.ico/.png) & 3 bộ font Unicode Tiếng Việt nhúng
│   ├── minpdf-core/            # Lõi PDF thuần Rust: ISO 32000 /Annots, AES-256, PKCS#7/PAdES, Redaction, Optimize, OS Font Scanner
│   ├── minpdf-ui/              # Lớp tiện ích giao diện Iced 0.14 + cache icon Lucide SVG
│   ├── minpdf-iced/            # Ứng dụng Desktop MinPDF.exe (PDFium FFI + Canvas + Trình chiếu + OTA Updater)
│   ├── minpdf-setup-iced/      # Trình cài đặt & gỡ cài đặt bản địa MinSetup (UAC, Silent OTA, Registry)
│   ├── minpdf-sfx/             # Bộ đóng gói & stub giải nén Solid Zstd-19 tự kiểm chứng SHA-256
│   └── vendor/win-x64/         # pdfium.dll x64 (bỏ qua trong Git, pin SHA-256 trên CI)
├── vendor/mindesign/           # MinDesign tokens, UI shaders/backdrop Win11 & bản vá DirectComposition cho iced_wgpu/iced_winit
└── scripts/                    # build-native-installer.ps1 & verify-version-parity.ps1
```

---

## Khởi Chạy Phát Triển (Windows 10 / 11 x64)

Yêu cầu: **Rust stable toolchain (MSVC x64)** và tệp `crates/vendor/win-x64/pdfium.dll` (Chromium `8206`).

```powershell
# Kiểm tra định dạng, Clippy nghiêm ngặt và toàn bộ kiểm thử tự động
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --no-fail-fast

# Khởi chạy ứng dụng MinPDF Studio ở chế độ Debug
cargo run --bin MinPDF

# Đóng gói bộ cài đặt 1 tệp (MinPDF-<version>-Setup.exe + SHA256SUMS.txt + latest.json)
.\scripts\verify-version-parity.ps1
.\scripts\build-native-installer.ps1
```

---

## Kiểm Chứng Chuỗi Cung Ứng & Phát Hành

- Mọi PR và push lên `main` đều chạy toàn bộ `verify-workspace` trên GitHub Actions (kiểm tra version parity, xác thực SHA-256 của `pdfium-win-x64.tgz` & `pdfium.dll`, `cargo fmt`, `cargo clippy -D warnings`, và `cargo test --locked --workspace`).
- Đẩy tag `vX.Y.Z` khớp với `[workspace.package].version` để tự động tạo bản phát hành GitHub Release gồm `MinPDF-X.Y.Z-Setup.exe`, `SHA256SUMS.txt` và `latest.json`.
