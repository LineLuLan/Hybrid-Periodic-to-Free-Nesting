# HPFN roadmap hoàn chỉnh

Ngày: 2026-12-13. Người viết: Claude cho Line.

## TL;DR

- Đổi cách chọn: bỏ chọn trên mẫu 25 file, chạy đủ 1000 file trên máy trường cho 3 cấu hình (x1 làm mốc và 2 ứng viên). Kết quả từng file còn dùng làm dữ liệu cho bộ chọn cấu hình theo file, phần AI trong proposal gốc.
- Làm thêm "Bảng thí nghiệm": trang web so cấu hình theo từng file, bố cục khác hẳn kiểu xem một lời giải.
- Code đã lên nhánh `main` của repo GitHub. Repo để public theo quyết định của Line ngày 2026-12-13.

## Hiện trạng

| Hạng mục | Trạng thái | Bằng chứng |
|---|---|---|
| Solver: lát ô + DP, dịch khít, đua n + 1 | DONE | đã kiểm tra trên máy: test xanh, ne = 0 trên 50 file |
| Nhân đôi chu kỳ, co ô, giới hạn strike | DONE, đang đo | chain4 chạy đến khoảng 02:00 ngày 2026-12-14 |
| Xác nhận trên 25 file khác | OPEN | chain5 xong khoảng 04:00 ngày 2026-12-14 |
| Giải đuôi cuối tấm (P3 proposal) | OPEN | tôi đoán: không thấy code |
| Chọn cấu hình theo file (AI, proposal mục 4) | OPEN | tôi đoán: không thấy code |
| Chạy đủ 1000 file | OPEN | đã kiểm tra trên máy: mới chạy 50 file |
| Trang so sánh thí nghiệm | OPEN | `web/` hiện chỉ xem một lời giải |
| Push lên GitHub | DONE | Line chọn giữ repo public ngày 2026-12-13 |

## Lộ trình

```mermaid
flowchart LR
  R0[R0 Push main] --> R2[R2 Gói máy trường]
  R1[R1 Đọc kết quả đêm] --> R2
  R2 --> R3[R3 Chạy đủ 1000 file]
  R4[R4 Bảng thí nghiệm] --> R5[R5 Bộ chọn cấu hình]
  R3 --> R5
  R5 --> R6[R6 Giải đuôi]
  R6 --> R7[R7 Chốt và proposal]
```

| Bước | Việc | Ai làm | Xong khi |
|---|---|---|---|
| R0 | Push `main`, repo giữ public | Claude | `origin/main` có 99c4815 |
| R1 | So mọi cấu hình đêm 2026-12-13 với x1, chọn 2 ứng viên | Claude | Có `results/experiments.md` và 2 tên cấu hình |
| R2 | Gói chạy: exe build tĩnh, script chia shard, script gộp CSV | Codex làm, Claude kiểm | Chạy thử 2 shard × 2 file trên laptop, gộp ra 1 CSV đúng 4 dòng |
| R3 | Chạy x1 và 2 ứng viên trên đủ 1000 file | Line mở máy, Claude ra lệnh qua terminal | 3 CSV, mỗi CSV 1000 dòng, ne = 0 |
| R4 | Trang Bảng thí nghiệm | Codex làm, Claude kiểm | Mở được 3 CSV đầy đủ, bấm ô ra 2 sơ đồ |
| R5 | Bộ chọn cấu hình theo file, kiểm trên 20% file giữ lại | Codex làm, Claude kiểm | Tổng số bộ khi chọn theo file cao hơn cấu hình tốt nhất đứng một mình |
| R6 | Giải đuôi cuối tấm | Codex làm, Claude kiểm | Thắng x1 theo sign test trên 1000 file |
| R7 | Chạy lại đủ 1000 file cho bản cuối, sửa proposal mục 2, 3, 8 | Claude, Line duyệt gist | Proposal khớp code và số đo thật |

R4 không cần chờ R3 vì trang đọc được CSV đang chạy dở. R5 và R6 độc lập với nhau, có thể làm song song nếu kịp.

## Chạy trên máy trường

Ước lượng thời gian (tôi đoán, tùy số nhân máy trường):

- Mỗi tiến trình bench dùng 8 luồng (`src/solve.rs:90`), mỗi file đúng 100 giây. Một cấu hình trên 1000 file mất 27,8 giờ cho một tiến trình.
- Máy 16 nhân thật chạy được 2 shard, máy 32 nhân chạy được 4 shard. Laptop chạy thêm 1 shard.
- 3 cấu hình cần 83 giờ-tiến trình. Với 3 làn song song mất khoảng 28 giờ, với 5 làn mất khoảng 17 giờ.

Cách làm:

1. Chép qua AnyDesk file transfer: `hpfn.exe`, `data/train`, script chia shard. Không cần git, nên không phải đăng nhập GitHub trên máy chung.
2. Bench đã có `--resume`. Mất kết nối AnyDesk hoặc máy khởi động lại thì chạy lại đúng lệnh, file đã xong được bỏ qua.
3. Mỗi shard ghi CSV riêng. Chép CSV về laptop vài giờ một lần rồi gộp.
4. So x1 với ứng viên chỉ trong cùng một máy. Số trên máy trường không đem so với số trên laptop.

Rủi ro cần Line kiểm trước:

- Máy phòng lab có thể cài Deep Freeze hoặc tự đăng xuất ban đêm. Khi đó kết quả chưa chép về sẽ mất.
- Máy có thể vào chế độ ngủ. Cần đặt chế độ nguồn không ngủ trong lúc chạy.
- Máy cần gói Visual C++ runtime, trừ khi build exe tĩnh ở R2.

## Bảng thí nghiệm (R4)

Trang tham khảo Line gửi là trang xem một lời giải: tấm vải lớn, thẻ chỉ số, chú giải bộ, danh sách mảnh, ô kiểm định. Bảng thí nghiệm trả lời câu hỏi khác: cấu hình nào thắng, thắng ở file nào, vì sao.

| Vùng | Nội dung | Khác trang tham khảo ở đâu |
|---|---|---|
| Bảng xếp hạng | Mỗi cấu hình một dòng: tổng bộ, chênh với x1, thắng/hòa/thua, p, số file đã chạy | Bảng gọn, không có thẻ chỉ số lớn |
| Ma trận file × cấu hình | Mỗi ô tô màu theo chênh số bộ so với x1: thua cam, hòa xám, thắng xanh lục. Sắp được theo n_max, số mảnh, khoảng hụt n_max − n | Nhìn cả 1000 file một lúc |
| So hai sơ đồ | Bấm một ô: sơ đồ x1 và sơ đồ cấu hình đó xếp chồng trên dưới, cùng tỉ lệ, kèm vạch chiều dài đã dùng | So sánh, không xem đơn lẻ |
| Phân bố khoảng hụt | Biểu đồ dải chấm n_max − n theo cấu hình | Thấy cấu hình nào kéo đuôi xấu |
| Tiến độ shard | Số dòng CSV mỗi shard và thời điểm dòng cuối | Theo dõi máy trường từ xa |

Phong cách: nền tối có chế độ sáng, chữ số dạng monospace, màu chỉ dùng để mã hóa thắng hoặc thua. Không dùng màu cầu vồng theo bộ. Công nghệ: HTML và JS tĩnh trong `web/`, mở bằng `python -m http.server`, không thư viện ngoài, không tốn phí.

## Rủi ro

| Rủi ro | Hậu quả | Cách giảm |
|---|---|---|
| Repo public | Team khác đọc được code và proposal | Line chấp nhận ngày 2026-12-13; không đưa dữ liệu BTC lên repo |
| Máy trường bị reset | Mất kết quả chưa chép về | `--resume` và chép CSV định kỳ |
| Hai shard tranh băng thông bộ nhớ | Mỗi file tìm kiếm ít hơn một chút | So mọi cấu hình trong cùng điều kiện máy |
| Bộ chọn khớp quá mức trên train | Số đẹp trên train, kém trên đề thật | Giữ 20% file, chia theo nhóm bộ mẫu |
