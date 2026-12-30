import { PDFDocument, rgb } from '@cantoo/pdf-lib';
import pkg from '../../../package.json';
import { loadUnicodeFonts } from './pdfSerializer';

/**
 * Generates a rich 3-page bilingual Vietnamese & English interactive PDF
 * containing headings, technical copy, sensitive sample data (Email/Phone/CCCD)
 * for Search & Redaction tests, AcroForm inputs, and a signature area.
 */
export async function generateInteractiveSamplePdf(): Promise<Uint8Array> {
  const doc = await PDFDocument.create();
  const fonts = await loadUnicodeFonts(doc);
  const safe = (t: string) =>
    fonts.unicodeSupported
      ? t
      : t
          .normalize('NFD')
          .replace(/[\u0300-\u036f]/g, '')
          .replace(/đ/g, 'd')
          .replace(/Đ/g, 'D');

  doc.setTitle('MinPDF — Hồ Sơ Kiến Trúc & Hợp Đồng Mẫu');
  doc.setAuthor('MinPDF Editorial Studio');
  doc.setSubject('Interactive PDF Reader & Editor Showcase');
  doc.setKeywords(['MinPDF', 'Editorial', 'Warm Ochre', 'PDF Editor', 'Tiếng Việt']);
  doc.setCreator(`MinPDF v${pkg.version || '3.3.0'}`);

  // --- PAGE 1: Executive Brief & Direct Text Editing Sandbox ---
  const p1 = doc.addPage([595.28, 841.89]);
  // Espresso Slate header banner + Warm Ochre editorial accent rule
  p1.drawRectangle({
    x: 0,
    y: 742,
    width: 595.28,
    height: 100,
    color: rgb(0.078, 0.071, 0.063), // Espresso #141210
  });
  p1.drawRectangle({
    x: 0,
    y: 740,
    width: 595.28,
    height: 3,
    color: rgb(0.831, 0.576, 0.243), // Warm Ochre #D4933E
  });

  p1.drawText(safe('MINPDF STUDIO — EDITORIAL PDF'), {
    x: 48,
    y: 798,
    size: 11,
    font: fonts.mono,
    color: rgb(0.831, 0.576, 0.243),
  });
  p1.drawText(safe('HỒ SƠ KỸ THUẬT & HỢP ĐỒNG MẪU TƯƠNG TÁC'), {
    x: 48,
    y: 766,
    size: 18,
    font: fonts.sansBold,
    color: rgb(0.957, 0.945, 0.925),
  });

  p1.drawText(safe('1. Tổng Quan Không Gian Xử Lý PDF Toàn Diện'), {
    x: 48,
    y: 696,
    size: 14,
    font: fonts.sansBold,
    color: rgb(0.07, 0.11, 0.22),
  });

  const p1Paragraphs = [
    'Tài liệu mẫu này được tạo tự động bởi MinPDF nhằm kiểm chứng đầy đủ các tính năng chuyên sâu:',
    'đọc mượt tốc độ cao, chế độ Obsidian Smart Dark Mode, chú thích vector, vẽ tay, đo bản vẽ kỹ thuật,',
    'chỉnh sửa văn bản gốc hỗ trợ trọn vẹn dấu Tiếng Việt Unicode, điền biểu mẫu AcroForm, ký điện tử,',
    'che xóa dữ liệu mật True Redaction, nhận diện OCR Việt-Anh và nén tối ưu dung lượng bằng Rust.',
  ];
  p1Paragraphs.forEach((line, idx) => {
    p1.drawText(safe(line), {
      x: 48,
      y: 668 - idx * 19,
      size: 10.5,
      font: fonts.sans,
      color: rgb(0.18, 0.23, 0.32),
    });
  });

  // Visual diagram box to verify Smart Dark Mode color preservation
  p1.drawRectangle({
    x: 48,
    y: 472,
    width: 499,
    height: 106,
    color: rgb(0.98, 0.965, 0.94),
    borderColor: rgb(0.714, 0.443, 0.11),
    borderWidth: 1.2,
  });
  p1.drawText(safe('Hiệu Năng Động Cơ Kép (Tauri v2 Rust + Web Workers)'), {
    x: 64,
    y: 554,
    size: 11.5,
    font: fonts.sansBold,
    color: rgb(0.15, 0.13, 0.11),
  });
  // Metric bars
  const metrics = [
    { label: 'Render 60fps Virtualized', ratio: 0.94, color: rgb(0.831, 0.576, 0.243) },
    { label: 'Rust Atomic Save & Merge', ratio: 0.98, color: rgb(0.435, 0.518, 0.639) },
    { label: 'Unicode Vietnamese FontKit', ratio: 1.0, color: rgb(0.06, 0.62, 0.46) },
  ];
  metrics.forEach((m, i) => {
    const by = 528 - i * 22;
    p1.drawText(safe(m.label), {
      x: 64,
      y: by,
      size: 9.5,
      font: fonts.sans,
      color: rgb(0.2, 0.27, 0.38),
    });
    p1.drawRectangle({ x: 245, y: by - 1, width: 270, height: 10, color: rgb(0.86, 0.9, 0.96) });
    p1.drawRectangle({ x: 245, y: by - 1, width: 270 * m.ratio, height: 10, color: m.color });
  });

  // Sensitive info block for Regex Search & True Redaction demo
  p1.drawText(safe('2. Khu Vực Dữ Liệu Nhạy Cảm (Dùng Thử Quét Regex & True Redaction)'), {
    x: 48,
    y: 432,
    size: 13,
    font: fonts.sansBold,
    color: rgb(0.07, 0.11, 0.22),
  });
  const sensitiveLines = [
    'Đại diện pháp lý: Nguyễn Minh Khôi — Giám đốc Kỹ thuật',
    'Số CCCD định danh: 079200481920',
    'Số điện thoại liên hệ: 0912345678',
    'Email nội bộ: khoi.nguyen@minpdf-studio.vn',
    'Mã tài khoản đối soát: 4532-8910-2241-9088',
  ];
  sensitiveLines.forEach((line, i) => {
    p1.drawText(safe(line), {
      x: 56,
      y: 404 - i * 21,
      size: 10.5,
      font: fonts.mono,
      color: rgb(0.15, 0.19, 0.28),
    });
  });

  // Technical Blueprint box for Measurement Tools demo
  p1.drawText(safe('3. Khung Bản Vẽ Kỹ Thuật (Dùng Thử Công Cụ Đo Khoảng Cách / Diện Tích)'), {
    x: 48,
    y: 266,
    size: 13,
    font: fonts.sansBold,
    color: rgb(0.07, 0.11, 0.22),
  });
  p1.drawRectangle({
    x: 56,
    y: 112,
    width: 280,
    height: 136,
    borderColor: rgb(0.714, 0.443, 0.11),
    borderWidth: 1.5,
    color: rgb(0.98, 0.97, 0.95),
  });
  p1.drawLine({
    start: { x: 56, y: 180 },
    end: { x: 336, y: 180 },
    thickness: 0.8,
    color: rgb(0.58, 0.64, 0.72),
    dashArray: [4, 4],
  });
  p1.drawLine({
    start: { x: 196, y: 112 },
    end: { x: 196, y: 248 },
    thickness: 0.8,
    color: rgb(0.58, 0.64, 0.72),
    dashArray: [4, 4],
  });
  p1.drawText(safe('Khu vực A: 280pt × 136pt'), {
    x: 122,
    y: 190,
    size: 10,
    font: fonts.mono,
    color: rgb(0.14, 0.34, 0.65),
  });

  p1.drawText(safe('Trang 1 / 3 — MinPDF Interactive Showcase'), {
    x: 200,
    y: 34,
    size: 9,
    font: fonts.sans,
    color: rgb(0.45, 0.52, 0.62),
  });

  // --- PAGE 2: Interactive AcroForm & Signature Page ---
  const p2 = doc.addPage([595.28, 841.89]);
  p2.drawText(safe('BIỂU MẪU XÁC NHẬN & KÝ SỐ ĐIỆN TỬ (ACROFORM)'), {
    x: 48,
    y: 780,
    size: 16,
    font: fonts.sansBold,
    color: rgb(0.07, 0.11, 0.22),
  });
  p2.drawLine({
    start: { x: 48, y: 768 },
    end: { x: 547, y: 768 },
    thickness: 1.5,
    color: rgb(0.831, 0.576, 0.243),
  });

  const form = doc.getForm();
  p2.drawText(safe('Họ và tên người phê duyệt:'), { x: 48, y: 730, size: 11, font: fonts.sansBold });
  const nameField = form.createTextField('approver_name');
  nameField.setText('Nguyen Minh Khoi');
  nameField.addToPage(p2, {
    x: 230,
    y: 722,
    width: 310,
    height: 24,
    borderColor: rgb(0.23, 0.51, 0.96),
    borderWidth: 1,
    backgroundColor: rgb(0.96, 0.98, 1),
  });

  p2.drawText(safe('Đơn vị / Phòng ban:'), { x: 48, y: 686, size: 11, font: fonts.sansBold });
  const deptField = form.createTextField('department');
  deptField.setText('Product Engineering');
  deptField.addToPage(p2, {
    x: 230,
    y: 678,
    width: 310,
    height: 24,
    borderColor: rgb(0.23, 0.51, 0.96),
    borderWidth: 1,
    backgroundColor: rgb(0.96, 0.98, 1),
  });

  p2.drawText(safe('Trạng thái kiểm duyệt:'), { x: 48, y: 642, size: 11, font: fonts.sansBold });
  const approvedBox = form.createCheckBox('is_approved');
  approvedBox.check();
  approvedBox.addToPage(p2, {
    x: 230,
    y: 638,
    width: 18,
    height: 18,
    borderColor: rgb(0.714, 0.443, 0.11),
    borderWidth: 1.2,
  });
  p2.drawText(safe('Đã thẩm định và chấp thuận toàn bộ điều khoản'), {
    x: 258,
    y: 642,
    size: 10.5,
    font: fonts.sans,
    color: rgb(0.2, 0.25, 0.35),
  });

  p2.drawText(safe('Ghi chú bổ sung:'), { x: 48, y: 590, size: 11, font: fonts.sansBold });
  const notesField = form.createTextField('review_notes');
  notesField.enableMultiline();
  notesField.setText('San sang trien khai ban chinh thuc.');
  notesField.addToPage(p2, {
    x: 48,
    y: 500,
    width: 492,
    height: 80,
    borderColor: rgb(0.23, 0.51, 0.96),
    borderWidth: 1,
    backgroundColor: rgb(0.96, 0.98, 1),
  });

  // Signature block
  p2.drawRectangle({
    x: 48,
    y: 310,
    width: 230,
    height: 120,
    borderColor: rgb(0.45, 0.55, 0.7),
    borderWidth: 1,
    borderDashArray: [5, 4],
  });
  p2.drawText(safe('Vùng Đóng Chữ Ký Bên A'), {
    x: 92,
    y: 412,
    size: 10,
    font: fonts.sansBold,
    color: rgb(0.35, 0.42, 0.54),
  });
  p2.drawRectangle({
    x: 310,
    y: 310,
    width: 230,
    height: 120,
    borderColor: rgb(0.45, 0.55, 0.7),
    borderWidth: 1,
    borderDashArray: [5, 4],
  });
  p2.drawText(safe('Vùng Đóng Chữ Ký Bên B'), {
    x: 356,
    y: 412,
    size: 10,
    font: fonts.sansBold,
    color: rgb(0.35, 0.42, 0.54),
  });

  p2.drawText(safe('Trang 2 / 3 — AcroForm & e-Signature Ready'), {
    x: 196,
    y: 34,
    size: 9,
    font: fonts.sans,
    color: rgb(0.45, 0.52, 0.62),
  });

  // --- PAGE 3: Page Organization, Watermark & Export Reference ---
  const p3 = doc.addPage([595.28, 841.89]);
  p3.drawText(safe('PHỤ LỤC: HƯỚNG DẪN PHÍM TẮT & QUY TRÌNH CHUYÊN SÂU'), {
    x: 48,
    y: 780,
    size: 15,
    font: fonts.sansBold,
    color: rgb(0.07, 0.11, 0.22),
  });

  const shortcuts = [
    ['Ctrl + K', 'Mở Command Palette — tìm nhanh mọi công cụ & nhảy trang (:3)'],
    ['Ctrl + S', 'Lưu trực tiếp nguyên tử (Atomic In-Place Save trên Desktop)'],
    ['Ctrl + F', 'Tìm kiếm toàn văn hỗ trợ Regex & đánh dấu Redaction hàng loạt'],
    ['Ctrl + Z / Y', 'Hoàn tác & Làm lại tới 60 bước cho từng tab tài liệu'],
    ['Ctrl + +/-', 'Thu phóng mượt từ 25% đến 600%'],
    ['Click', 'Nhấp vào dòng chữ bất kỳ ở chế độ Sửa nội dung để sửa trực tiếp'],
  ];

  shortcuts.forEach(([key, desc], idx) => {
    const y = 720 - idx * 36;
    p3.drawRectangle({
      x: 48,
      y: y - 8,
      width: 112,
      height: 24,
      color: rgb(0.09, 0.08, 0.07),
      borderColor: rgb(0.831, 0.576, 0.243),
      borderWidth: 1,
    });
    p3.drawText(safe(key), {
      x: 60,
      y,
      size: 10,
      font: fonts.mono,
      color: rgb(0.831, 0.576, 0.243),
    });
    p3.drawText(safe(desc), {
      x: 174,
      y,
      size: 10.5,
      font: fonts.sans,
      color: rgb(0.18, 0.24, 0.34),
    });
  });

  p3.drawText(safe('Trang 3 / 3 — MinPDF Studio Editorial PDF'), {
    x: 196,
    y: 34,
    size: 9,
    font: fonts.sans,
    color: rgb(0.45, 0.52, 0.62),
  });

  return new Uint8Array(await doc.save());
}
