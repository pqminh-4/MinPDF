use crate::overlay::{EmbeddedUnicodeFont, FONT_MONO_REGULAR, FONT_SANS_BOLD, FONT_SANS_REGULAR};
use lopdf::{Dictionary, Document, Object, Stream};
use std::fmt::Write;

const A4_W: f64 = 595.28;
const A4_H: f64 = 841.89;
const APP_VER: &str = env!("CARGO_PKG_VERSION");

struct TextSpan<'a> {
    font_tag: &'a str,
    size: f64,
    x: f64,
    y: f64,
    rgb: (f64, f64, f64),
    text: &'a str,
}

fn draw_text(ops: &mut String, font: &mut EmbeddedUnicodeFont, span: TextSpan<'_>) {
    let (hex, _) = font.encode_hex_and_measure(span.text, span.size);
    let _ = writeln!(
        ops,
        "BT {} {:.2} Tf {:.3} {:.3} {:.3} rg {:.2} {:.2} Td {hex} Tj ET",
        span.font_tag, span.size, span.rgb.0, span.rgb.1, span.rgb.2, span.x, span.y
    );
}

/// Generates a crisp 3-page Vietnamese interactive editorial PDF 100% in pure Rust.
/// Includes true Unicode Type0 CIDFonts with ToUnicode CMaps so Google PDFium renders razor-sharp
/// Vietnamese diacritics AND supports text selection & Ctrl+F full-text search immediately!
pub fn generate_interactive_sample_pdf() -> Result<Vec<u8>, String> {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();

    let mut f_reg = EmbeddedUnicodeFont::new(FONT_SANS_REGULAR, "MinPDFSans-Regular");
    let mut f_bold = EmbeddedUnicodeFont::new(FONT_SANS_BOLD, "MinPDFSans-Bold");
    let mut f_mono = EmbeddedUnicodeFont::new(FONT_MONO_REGULAR, "MinPDFMono-Regular");

    let header_badge = format!("TẠP CHÍ KIẾN TRÚC  •  MINPDF {APP_VER}");
    let footer_p1 = format!("Trang 1 / 3  •  MinPDF Studio {APP_VER} Pure Rust Iced");
    let footer_p2 = format!("Trang 2 / 3  •  MinPDF Studio {APP_VER} Pure Rust Iced");
    let footer_p3 = format!("Trang 3 / 3  •  MinPDF Studio {APP_VER} Pure Rust Iced");
    let spec_heading = format!("Điều 2: Thông số ngăn xếp Native {APP_VER}");
    let shortcuts_heading = format!("PHỤ LỤC: PHÍM TẮT NHANH TRÊN MINPDF {APP_VER}");

    // ------------------------------------------------------------------
    // PAGE 1: KIẾN TRÚC KHÔNG GIAN 2026
    // ------------------------------------------------------------------
    let mut p1 = String::new();
    p1.push_str("1 1 1 rg 0 0 595.28 841.89 re f\n");
    p1.push_str("0.145 0.545 0.922 rg 0 838.39 595.28 3.5 re f\n");
    p1.push_str("0.925 0.953 0.992 rg 48 790 232 20 re f\n");
    draw_text(
        &mut p1,
        &mut f_mono,
        TextSpan {
            font_tag: "/F3",
            size: 8.8,
            x: 58.0,
            y: 796.5,
            rgb: (0.12, 0.38, 0.82),
            text: &header_badge,
        },
    );
    draw_text(
        &mut p1,
        &mut f_mono,
        TextSpan {
            font_tag: "/F3",
            size: 9.5,
            x: 486.0,
            y: 796.5,
            rgb: (0.44, 0.50, 0.58),
            text: "Số 04 • 2026",
        },
    );
    draw_text(
        &mut p1,
        &mut f_bold,
        TextSpan {
            font_tag: "/F2",
            size: 25.0,
            x: 48.0,
            y: 750.0,
            rgb: (0.06, 0.11, 0.19),
            text: "KIẾN TRÚC KHÔNG GIAN 2026",
        },
    );
    draw_text(&mut p1, &mut f_reg, TextSpan { font_tag: "/F1", size: 11.2, x: 48.0, y: 722.0, rgb: (0.28, 0.35, 0.45), text: "Giao thoa giữa vật liệu kính quang học VisionOS, động cơ PDFium C++ 120fps và Rust thuần." });
    p1.push_str("0.88 0.91 0.96 rg 48 702 499 1 re f\n");

    draw_text(
        &mut p1,
        &mut f_bold,
        TextSpan {
            font_tag: "/F2",
            size: 14.5,
            x: 48.0,
            y: 662.0,
            rgb: (0.06, 0.11, 0.19),
            text: "1. Kiến Trúc Thuần Rust (iced 0.14 + wgpu + PDFium)",
        },
    );
    draw_text(&mut p1, &mut f_reg, TextSpan { font_tag: "/F1", size: 10.8, x: 48.0, y: 638.0, rgb: (0.20, 0.25, 0.34), text: "Trong kỷ nguyên thiết kế 2026, các bề mặt hiển thị không còn bị giới hạn bởi khung viền cứng" });
    draw_text(&mut p1, &mut f_reg, TextSpan { font_tag: "/F1", size: 10.8, x: 48.0, y: 621.0, rgb: (0.20, 0.25, 0.34), text: "nhắc. Ngôn ngữ VisionOS Liquid Glass kết hợp WGSL GPU shader mang lại chiều sâu không gian" });
    draw_text(&mut p1, &mut f_reg, TextSpan { font_tag: "/F1", size: 10.8, x: 48.0, y: 604.0, rgb: (0.20, 0.25, 0.34), text: "tự nhiên, giữ mức RAM siêu nhẹ (~55 MB) và tốc độ phản hồi dưới 8ms trên mọi tài liệu lớn." });

    p1.push_str("0.953 0.969 0.992 rg 0.84 0.89 0.95 RG 0.8 w 48 456 499 124 re B\n");
    draw_text(
        &mut p1,
        &mut f_bold,
        TextSpan {
            font_tag: "/F2",
            size: 11.5,
            x: 66.0,
            y: 556.0,
            rgb: (0.06, 0.24, 0.48),
            text: "Hiệu Suất Tập Trung & Động Cơ Kép Thuần Rust (%)",
        },
    );
    draw_text(
        &mut p1,
        &mut f_mono,
        TextSpan {
            font_tag: "/F3",
            size: 9.0,
            x: 412.0,
            y: 556.0,
            rgb: (0.03, 0.56, 0.49),
            text: "● Sinh thái",
        },
    );
    draw_text(
        &mut p1,
        &mut f_mono,
        TextSpan {
            font_tag: "/F3",
            size: 9.0,
            x: 480.0,
            y: 556.0,
            rgb: (0.14, 0.46, 0.88),
            text: "● Quang học",
        },
    );

    draw_text(
        &mut p1,
        &mut f_reg,
        TextSpan {
            font_tag: "/F1",
            size: 10.0,
            x: 66.0,
            y: 526.0,
            rgb: (0.15, 0.21, 0.30),
            text: "Không gian Mở VisionOS (wgpu DX12)",
        },
    );
    draw_text(
        &mut p1,
        &mut f_mono,
        TextSpan {
            font_tag: "/F3",
            size: 10.0,
            x: 505.0,
            y: 526.0,
            rgb: (0.14, 0.46, 0.88),
            text: "96%",
        },
    );
    p1.push_str("0.88 0.92 0.96 rg 66 510 462 9 re f\n");
    p1.push_str("0.145 0.545 0.922 rg 66 510 442 9 re f\n");

    draw_text(
        &mut p1,
        &mut f_reg,
        TextSpan {
            font_tag: "/F1",
            size: 10.0,
            x: 66.0,
            y: 484.0,
            rgb: (0.15, 0.21, 0.30),
            text: "Động cơ PDFium C++ & Rust lopdf",
        },
    );
    draw_text(
        &mut p1,
        &mut f_mono,
        TextSpan {
            font_tag: "/F3",
            size: 10.0,
            x: 505.0,
            y: 484.0,
            rgb: (0.03, 0.56, 0.49),
            text: "92%",
        },
    );
    p1.push_str("0.88 0.92 0.96 rg 66 468 462 9 re f\n");
    p1.push_str("0.027 0.720 0.635 rg 66 468 424 9 re f\n");

    draw_text(
        &mut p1,
        &mut f_bold,
        TextSpan {
            font_tag: "/F2",
            size: 14.0,
            x: 48.0,
            y: 418.0,
            rgb: (0.06, 0.11, 0.19),
            text: "2. Khu Vực Kiểm Thử Chọn Chữ, Highlight & Tìm Kiếm (Ctrl+F)",
        },
    );
    draw_text(&mut p1, &mut f_reg, TextSpan { font_tag: "/F1", size: 10.8, x: 48.0, y: 394.0, rgb: (0.18, 0.24, 0.32), text: "Đặc biệt, sự cân bằng giữa độ tương phản quang học và ánh sáng nền dịu nhẹ giúp giảm thiểu" });
    draw_text(&mut p1, &mut f_reg, TextSpan { font_tag: "/F1", size: 10.8, x: 48.0, y: 377.0, rgb: (0.18, 0.24, 0.32), text: "40% tình trạng mỏi mắt kỹ thuật số khi xử lý các tài liệu nghiên cứu và bản vẽ chuyên sâu." });
    draw_text(
        &mut p1,
        &mut f_mono,
        TextSpan {
            font_tag: "/F3",
            size: 10.0,
            x: 48.0,
            y: 348.0,
            rgb: (0.20, 0.30, 0.44),
            text: "Mã hồ sơ: MINPDF-2026-VN-0891  •  Kỹ sư: Nguyễn Minh Khôi",
        },
    );
    draw_text(
        &mut p1,
        &mut f_mono,
        TextSpan {
            font_tag: "/F3",
            size: 10.0,
            x: 48.0,
            y: 331.0,
            rgb: (0.20, 0.30, 0.44),
            text: "Liên hệ: khoi.nguyen@minpdf-studio.vn  •  TP. Hồ Chí Minh, Việt Nam",
        },
    );

    draw_text(
        &mut p1,
        &mut f_bold,
        TextSpan {
            font_tag: "/F2",
            size: 14.0,
            x: 48.0,
            y: 290.0,
            rgb: (0.06, 0.11, 0.19),
            text: "3. Khung Thực Hành Vẽ Vector, Đóng Dấu & Thêm Văn Bản (T / P / R / S)",
        },
    );
    p1.push_str("0.96 0.975 0.995 rg 0.22 0.56 0.92 RG 1.2 w [6 4] 0 d 48 86 499 186 re B\n");
    p1.push_str("[] 0 d\n");
    draw_text(&mut p1, &mut f_reg, TextSpan { font_tag: "/F1", size: 10.5, x: 118.0, y: 174.0, rgb: (0.45, 0.52, 0.62), text: "Thử kéo vẽ tự do (P), tạo hình khối (R), đóng dấu (S) hoặc thêm chữ Unicode (T) tại đây" });
    draw_text(
        &mut p1,
        &mut f_mono,
        TextSpan {
            font_tag: "/F3",
            size: 8.5,
            x: 48.0,
            y: 42.0,
            rgb: (0.48, 0.54, 0.62),
            text: &footer_p1,
        },
    );

    // ------------------------------------------------------------------
    // PAGE 2: ĐIỀU KHOẢN BẢO MẬT & KIẾN TRÚC LÕI RUST
    // ------------------------------------------------------------------
    let mut p2 = String::new();
    p2.push_str("1 1 1 rg 0 0 595.28 841.89 re f\n");
    p2.push_str("0.220 0.741 0.973 rg 48 790 499 2.5 re f\n");
    draw_text(
        &mut p2,
        &mut f_bold,
        TextSpan {
            font_tag: "/F2",
            size: 18.0,
            x: 48.0,
            y: 756.0,
            rgb: (0.06, 0.11, 0.19),
            text: "ĐIỀU KHOẢN BẢO MẬT & TIÊU CHUẨN CHẤT LƯỢNG",
        },
    );
    draw_text(
        &mut p2,
        &mut f_bold,
        TextSpan {
            font_tag: "/F2",
            size: 12.5,
            x: 48.0,
            y: 712.0,
            rgb: (0.08, 0.34, 0.68),
            text: "Điều 1: Xử lý ngoại tuyến 100% cục bộ bằng Rust & PDFium",
        },
    );
    draw_text(&mut p2, &mut f_reg, TextSpan { font_tag: "/F1", size: 10.8, x: 48.0, y: 690.0, rgb: (0.20, 0.25, 0.34), text: "Mọi thao tác mở tệp, trích xuất văn bản, nén Rayon, gộp tệp và đóng dấu vector Form XObject" });
    draw_text(&mut p2, &mut f_reg, TextSpan { font_tag: "/F1", size: 10.8, x: 48.0, y: 673.0, rgb: (0.20, 0.25, 0.34), text: "đều diễn ra hoàn toàn trên máy người dùng. Không gửi tài liệu ra máy chủ bên ngoài." });

    draw_text(
        &mut p2,
        &mut f_bold,
        TextSpan {
            font_tag: "/F2",
            size: 12.5,
            x: 48.0,
            y: 628.0,
            rgb: (0.08, 0.34, 0.68),
            text: &spec_heading,
        },
    );
    let rows = [
        (
            "Giao diện GPU",
            "Rust iced 0.14 + wgpu DirectX 12 / Vulkan + WGSL Shaders",
        ),
        (
            "Hiển thị PDF",
            "Google PDFium C++ x64 (HiDPI + Smart Dark Obsidian)",
        ),
        (
            "Xử lý cấu trúc",
            "Rust minpdf-core (lopdf + Rayon + Atomic Save)",
        ),
        (
            "Định dạng chữ",
            "TrueType Unicode Type0 CIDFont + ToUnicode CMap",
        ),
        (
            "Chế độ trình chiếu",
            "Toàn màn hình F5 • Đèn Laser (L) • Bút vẽ (P) • Màn đen (B)",
        ),
    ];
    for (idx, (k, v)) in rows.iter().enumerate() {
        let y = 592.0 - (idx as f64) * 38.0;
        let _ = writeln!(p2, "0.96 0.97 0.99 rg 48 {:.1} 499 30 re f", y - 8.0);
        draw_text(
            &mut p2,
            &mut f_bold,
            TextSpan {
                font_tag: "/F2",
                size: 10.2,
                x: 58.0,
                y: y + 4.0,
                rgb: (0.08, 0.14, 0.24),
                text: k,
            },
        );
        draw_text(
            &mut p2,
            &mut f_reg,
            TextSpan {
                font_tag: "/F1",
                size: 10.2,
                x: 198.0,
                y: y + 4.0,
                rgb: (0.24, 0.30, 0.40),
                text: v,
            },
        );
    }
    draw_text(
        &mut p2,
        &mut f_mono,
        TextSpan {
            font_tag: "/F3",
            size: 8.5,
            x: 48.0,
            y: 42.0,
            rgb: (0.48, 0.54, 0.62),
            text: &footer_p2,
        },
    );

    // ------------------------------------------------------------------
    // PAGE 3: PHỤ LỤC PHÍM TẮT NHANH
    // ------------------------------------------------------------------
    let mut p3 = String::new();
    p3.push_str("1 1 1 rg 0 0 595.28 841.89 re f\n");
    p3.push_str("0.027 0.720 0.635 rg 48 790 499 2.5 re f\n");
    draw_text(
        &mut p3,
        &mut f_bold,
        TextSpan {
            font_tag: "/F2",
            size: 18.0,
            x: 48.0,
            y: 756.0,
            rgb: (0.06, 0.11, 0.19),
            text: &shortcuts_heading,
        },
    );

    let keys = [
        (
            "Ctrl+O  /  Ctrl+S",
            "Mở tệp PDF mới / Lưu tệp nguyên tử an toàn",
        ),
        (
            "Ctrl+K  /  Ctrl+G",
            "Mở Bảng lệnh nhanh (Command Palette) / Nhảy trang",
        ),
        (
            "Ctrl+F  /  F3",
            "Tìm kiếm toàn văn trong PDF / Chuyển kết quả kế tiếp",
        ),
        (
            "Ctrl+Shift+D",
            "Bật/Tắt nhanh chế độ Giấy tối Smart Obsidian",
        ),
        ("F5", "Khởi chạy Trình chiếu toàn màn hình chuyên nghiệp"),
        (
            "V / H / M / U / P / T",
            "Chọn chữ, Bàn tay, Highlight, Gạch chân, Bút vẽ, Thêm chữ",
        ),
        (
            "R / A / N / S / E / C",
            "Hình chữ nhật, Mũi tên, Ghi chú, Con dấu, Tẩy, Cắt lề",
        ),
        ("?  hoặc  Ctrl+/", "Mở nhanh Bảng tra cứu toàn bộ phím tắt"),
    ];
    for (idx, (shortcut, desc)) in keys.iter().enumerate() {
        let y = 704.0 - (idx as f64) * 44.0;
        let _ = writeln!(p3, "0.94 0.96 0.99 rg 48 {:.1} 152 26 re f", y - 7.0);
        draw_text(
            &mut p3,
            &mut f_mono,
            TextSpan {
                font_tag: "/F3",
                size: 9.8,
                x: 56.0,
                y: y + 3.0,
                rgb: (0.10, 0.42, 0.85),
                text: shortcut,
            },
        );
        draw_text(
            &mut p3,
            &mut f_reg,
            TextSpan {
                font_tag: "/F1",
                size: 10.5,
                x: 214.0,
                y: y + 3.0,
                rgb: (0.16, 0.22, 0.30),
                text: desc,
            },
        );
    }
    draw_text(
        &mut p3,
        &mut f_mono,
        TextSpan {
            font_tag: "/F3",
            size: 8.5,
            x: 48.0,
            y: 42.0,
            rgb: (0.48, 0.54, 0.62),
            text: &footer_p3,
        },
    );

    // Embed used fonts ONCE across all 3 pages!
    let f1_id = f_reg.write_to_doc(&mut doc);
    let f2_id = f_bold.write_to_doc(&mut doc);
    let f3_id = f_mono.write_to_doc(&mut doc);

    let mut fonts = Dictionary::new();
    fonts.set("F1", Object::Reference(f1_id));
    fonts.set("F2", Object::Reference(f2_id));
    fonts.set("F3", Object::Reference(f3_id));

    let mut resources = Dictionary::new();
    resources.set("Font", Object::Dictionary(fonts));
    let res_id = doc.add_object(resources);

    let mut kids = Vec::new();
    for stream_str in [p1, p2, p3] {
        let content_id = doc.add_object(Stream::new(Dictionary::new(), stream_str.into_bytes()));
        let mut page = Dictionary::new();
        page.set("Type", Object::Name(b"Page".to_vec()));
        page.set("Parent", Object::Reference(pages_id));
        page.set(
            "MediaBox",
            Object::Array(vec![
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(A4_W as f32),
                Object::Real(A4_H as f32),
            ]),
        );
        page.set("Resources", Object::Reference(res_id));
        page.set("Contents", Object::Reference(content_id));
        kids.push(Object::Reference(doc.add_object(page)));
    }

    let mut pages = Dictionary::new();
    pages.set("Type", Object::Name(b"Pages".to_vec()));
    pages.set("Count", Object::Integer(kids.len() as i64));
    pages.set("Kids", Object::Array(kids));
    doc.objects.insert(pages_id, Object::Dictionary(pages));

    let mut catalog = Dictionary::new();
    catalog.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog.set("Pages", Object::Reference(pages_id));
    let catalog_id = doc.add_object(catalog);
    doc.trailer.set("Root", Object::Reference(catalog_id));

    doc.compress();
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| format!("Failed generating sample PDF: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::{build_single_page_overlay_pdf, VectorOverlayShape, VectorOverlayText};

    #[test]
    fn sample_pdf_and_overlay_generate_valid_lopdf_documents() {
        let sample = generate_interactive_sample_pdf().expect("sample PDF generation");
        assert!(sample.len() > 20_000);
        let parsed = Document::load_mem(&sample).expect("load sample PDF with lopdf");
        assert_eq!(parsed.get_pages().len(), 3);

        let overlay = build_single_page_overlay_pdf(
            595.28,
            841.89,
            &[VectorOverlayShape {
                kind: "highlight".to_string(),
                color_hex: "#38BDF8".to_string(),
                opacity: 0.35,
                stroke_width: 2.0,
                dashed: false,
                rect: None,
                quad_rects: vec![[0.1, 0.2, 0.5, 0.03]],
                points: vec![],
                text: String::new(),
                ..Default::default()
            }],
            &[VectorOverlayText {
                x_norm: 0.1,
                y_norm: 0.72,
                w_norm: 0.5,
                h_norm: 0.06,
                text: "Chú thích Tiếng Việt thuần Rust!".to_string(),
                font_size: 14.0,
                bold: true,
                mono: false,
                color_hex: "#2563EB".to_string(),
                opacity: 1.0,
                ..Default::default()
            }],
        )
        .expect("overlay PDF generation");
        let ov_doc = Document::load_mem(&overlay).expect("load overlay PDF with lopdf");
        assert_eq!(ov_doc.get_pages().len(), 1);
    }
}
