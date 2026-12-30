# MinPDF — Editorial PDF Studio

> Trình đọc và chỉnh sửa PDF toàn diện siêu nhẹ xây dựng trên **Tauri v2 + Rust (`crates/minpdf-core`) + React 19 + TypeScript**, mang ngôn ngữ thiết kế **Editorial Reading Craft (Sequoia Tactile Craft)** với cặp giao diện **Espresso Slate Dark (`#D4933E` / `#6F84A3`)** và **Warm Paper Light (`#965910` / `#425978`)** đạt chuẩn tương phản WCAG AA.

---

## Tính Năng Nổi Bật

- **Đọc PDF tốc độ cao 60fps**: Render ảo hóa `PDF.js`, thumbnail ảo hóa bằng `IntersectionObserver`, hỗ trợ đa Tab, **Split-View** so sánh 2 tài liệu cuộn đồng bộ, **Smart Dark Page Mode** (4 chế độ giấy: Gốc, Obsidian Tối, Sepia Ấm, Slate Dịu), chuyển đổi nhanh **Dark ↔ Warm Paper Light** không nhấp nháy, Mục lục/Bookmarks, menu chuột phải ngữ cảnh, Cài đặt (`Ctrl+,`), khôi phục phiên đọc và tự động lưu nháp IndexedDB (chống mất dữ liệu khi tắt đột ngột).
- **Tìm kiếm toàn văn Unicode & Regex (`Ctrl+F`)**: Hỗ trợ phân biệt hoa/thường, cả từ Unicode (`Tiếng Việt có dấu`), biểu thức chính quy có bảo vệ ReDoS & hủy tìm kiếm tức thì.
- **Trình chiếu thật (`F5`)**: Toàn màn hình thật tự căn vừa từng Slide, hiệu ứng chuyển cảnh (*Fade / Slide / Zoom*), con trỏ **Laser Warm Ochre/Đỏ**, **bút vẽ thuyết trình trực tiếp**, tự động phát, màn hình đen/trắng (`B`/`W`), đồng hồ bấm giờ tách biệt và lưới chọn nhanh mọi Slide (`G`).
- **Chú thích, Vẽ tay & Đo đạc kỹ thuật**: Highlight, Gạch chân, Gạch sóng, Gạch ngang (có thanh thao tác nhanh khi bôi đen), Bút vẽ tay mượt, Hình học vector, Sticky Notes có phản hồi (`Enter`), Con dấu doanh nghiệp, đọc/ghi `/Annots` tương tác bản địa từ `minpdf-core`, và Bộ đo Khoảng cách / Chu vi / Diện tích hiệu chuẩn tỷ lệ.
- **Sửa chữ gốc & Thêm văn bản Tiếng Việt Unicode**: Nhúng font Tiếng Việt offline qua `fontkit v3` (kèm font chữ ký `Dancing Script` có dấu Tiếng Việt), tự động lấy mẫu màu chữ & màu nền gốc, thanh công cụ nổi tự tránh mép trang + bảng Typography đầy đủ.
- **Quản lý Trang, Gộp/Tách & Nén bằng Rust (`minpdf-core`)**: Kéo-thả sắp xếp trang, xoay, xóa, chèn trang trắng/từ PDF khác, cắt lề (`Crop` hỗ trợ tất cả / trang lẻ / trang chẵn), Watermark, Header/Footer & số Bates, Gộp/Tách PDF có mật khẩu và Nén giảm dung lượng bằng động cơ Rust thuần (`lopdf`, `flate2`, `image`, `rayon`).
- **AcroForm, Ký số tăng dần PAdES/PKCS#7, True Redaction & Bảo mật AES-256**: Điền & thiết kế Form, Két Chữ Ký Điện Tử + ký số tăng dần ISO 32000-1 bảo toàn đa chữ ký (RSA-2048 & ECDSA P-256/P-384), xác thực chuỗi X.509 & **Windows Root Store ngoại tuyến**, Che xóa vĩnh viễn dữ liệu mật (**True Redaction** đốt cứng ảnh & tẩy sạch đối tượng gốc, kèm quét Regex Email/SĐT/CCCD/Thẻ), mã hóa AES-256 R=6 hỗ trợ đầy đủ PDF 1.5+ `/ObjStm` & tẩy sạch Metadata.
- **OCR Tiếng Việt + Anh 100% ngoại tuyến**: Tự động kết hợp **Windows WinRT OCR (`Windows.Media.Ocr`)** bản địa và **Tesseract.js WASM** cục bộ, nhúng lớp chữ ẩn tìm kiếm được (**Sandwich PDF**) và xuất Markdown/HTML/Text/Ảnh.
- **Tự động cập nhật ký số mật mã (Signed Auto-Update)**: Tích hợp `tauri-plugin-updater` xác thực chữ ký Ed25519 trực tiếp từ GitHub Releases.

---

## Khởi Chạy Phát Triển

Yêu cầu: **Node.js 22+**, **pnpm 12+**, **Rust stable (MSVC trên Windows)**.

```powershell
# Cài đặt thư viện
pnpm install

# Chạy chế độ Web / PWA Preview (http://127.0.0.1:1420)
pnpm run dev:web

# Chạy ứng dụng Desktop Native Windows (Tauri v2 + Rust)
pnpm run tauri:dev

# Chạy toàn bộ bộ kiểm thử & kiểm tra chất lượng (ESLint + TypeScript + Vitest + Build + Rust Clippy & Tests)
pnpm run lint
pnpm run typecheck
pnpm run test:run
pnpm run build
cargo clippy -p minpdf-core --all-targets -- -D warnings
cargo test -p minpdf-core
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

## Đóng Gói & Phát Hành Bản Cập Nhật (Signed Release)

```powershell
# Đóng gói bản cài đặt Windows cục bộ (NSIS .exe Tiếng Việt/English)
pnpm run tauri:build

# Đồng bộ phiên bản, tạo tag & kích hoạt GitHub Actions phát hành (NSIS + Portable .zip + Ed25519 latest.json)
pnpm run release:gh -- 3.3.0 --notes "Mô tả thay đổi phiên bản mới"
```
