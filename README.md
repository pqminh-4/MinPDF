# MinPDF — Editorial PDF Studio

> Trình đọc và chỉnh sửa PDF toàn diện siêu nhẹ xây dựng trên **Tauri v2 + Rust (`crates/minpdf-core`) + React 19 + TypeScript**, mang ngôn ngữ thiết kế **Editorial Reading Craft (Sequoia Tactile Craft)** với cặp giao diện **Espresso Slate Dark (`#D4933E` / `#6F84A3`)** và **Warm Paper Light (`#B6711C` / `#4E6585`)**.

---

## Tính Năng Nổi Bật

- **Đọc PDF tốc độ cao 60fps**: Render ảo hóa `PDF.js`, hỗ trợ đa Tab, **Split-View** so sánh 2 tài liệu cuộn đồng bộ, **Smart Dark Page Mode** (4 chế độ giấy: Gốc, Obsidian Tối, Sepia Ấm, Slate Dịu), chuyển đổi nhanh **Dark ↔ Warm Paper Light** trên thanh tiêu đề, Mục lục/Bookmarks tùy chỉnh và Tìm kiếm toàn văn hỗ trợ **Regex (`Ctrl+F`)**.
- **Trình chiếu thật (`F5`)**: Toàn màn hình thật tự căn vừa từng Slide, hiệu ứng chuyển cảnh (*Fade / Slide / Zoom*), con trỏ **Laser Warm Ochre/Đỏ**, **bút vẽ thuyết trình trực tiếp**, tự động phát, màn hình đen/trắng (`B`/`W`), đồng hồ bấm giờ và lưới chọn nhanh mọi Slide (`G`).
- **Chú thích, Vẽ tay & Đo đạc kỹ thuật**: Highlight, Gạch chân, Gạch sóng, Gạch ngang (có thanh thao tác nhanh khi bôi đen), Bút vẽ tay mượt, Hình học vector, Sticky Notes có phản hồi, Con dấu doanh nghiệp, đọc `/Annots` bản địa từ `minpdf-core`, và Bộ đo Khoảng cách / Chu vi / Diện tích hiệu chuẩn tỷ lệ.
- **Sửa chữ gốc & Thêm văn bản Tiếng Việt Unicode**: Nhúng font Tiếng Việt offline qua `fontkit v3`, tự động lấy mẫu màu chữ & màu nền gốc, thanh công cụ nổi trực tiếp trên khối chữ + bảng Typography đầy đủ (căn lề, đậm/nghiêng/gạch chân/gạch ngang, giãn dòng, giãn chữ, nền/viền/đệm, xoay góc).
- **Quản lý Trang, Gộp/Tách & Nén bằng Rust (`minpdf-core`)**: Kéo-thả sắp xếp trang, xoay, xóa, chèn trang trắng, cắt lề (`Crop`), Watermark, Header/Footer & số Bates, Gộp/Tách PDF lớn và Nén giảm dung lượng bằng động cơ Rust thuần (`lopdf`, `flate2`, `image`, `rayon`).
- **AcroForm, Ký số tăng dần PAdES/PKCS#7, True Redaction & Bảo mật AES-256**: Điền & thiết kế Form, Két Chữ Ký Điện Tử + ký số tăng dần ISO 32000-1 bảo toàn đa chữ ký, kiểm duyệt chữ ký qua object-graph bản địa, Che xóa vĩnh viễn dữ liệu mật (**True Redaction** kèm quét Regex Email/SĐT/CCCD/Thẻ), mã hóa AES-256 R=6 bản địa & tẩy sạch Metadata (hỗ trợ xuyên suốt PDF có mật khẩu).
- **OCR Tiếng Việt + Anh offline**: Nhận diện văn bản scan (`tesseract.js`), nhúng lớp chữ ẩn tìm kiếm được (**Sandwich PDF**) và xuất Markdown/HTML/Text/Ảnh.
- **Tự động cập nhật ký số mật mã (Signed Auto-Update)**: Tích hợp `tauri-plugin-updater` xác thực chữ ký Ed25519 trực tiếp từ GitHub Releases.

---

## Khởi Chạy Phát Triển

Yêu cầu: **Node.js 20+**, **pnpm**, **Rust (MSVC trên Windows)**.

```powershell
# Cài đặt thư viện
pnpm install

# Chạy chế độ Web / PWA Preview (http://127.0.0.1:1420)
pnpm run dev:web

# Chạy ứng dụng Desktop Native Windows (Tauri v2 + Rust)
pnpm run tauri:dev

# Chạy bộ kiểm thử tự động (TypeScript + Vitest + Rust Clippy & Tests)
pnpm run test:run
pnpm run build
cargo clippy -p minpdf-core --all-targets -- -D warnings
cargo test -p minpdf-core
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

## Đóng Gói & Phát Hành Bản Cập Nhật (Signed Release)

```powershell
# Đóng gói bản cài đặt Windows cục bộ (.exe / .msi)
pnpm run tauri:build

# Phát hành 1 chạm lên GitHub Releases kèm chữ ký Ed25519 & latest.json
pnpm run release:gh -- 2.1.1 --notes "Mô tả thay đổi phiên bản mới"
```
