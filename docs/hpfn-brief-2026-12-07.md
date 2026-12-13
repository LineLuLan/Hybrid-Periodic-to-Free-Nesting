# HPFN: brief giải pháp xếp rập IT Hackathon 2026

2026-12-07 · Line · DRAFT

## TL;DR

- Giữ hướng "Periodic-to-Free" của Line, nhưng đổi vai: động cơ chính là tách chồng lấn kiểu sparrow trên toàn tấm vải, còn lát gạch tuần hoàn chỉ là nghiệm khởi đầu và nghiệm dự phòng.
- Ba điều quyết định thắng thua nằm ngoài thuật toán. Đó là output luôn hợp lệ (một file sai mất khoảng 18 bộ), cách BTC đo thời gian, và Điều 9 về mã viết trước ngày thi.
- Bước tiếp: Line gửi 12 câu hỏi ở mục 8 cho BTC, rồi đội chạy thí nghiệm E1 và E8 (mục 6.2) để lấy số liệu cho proposal.

## Bối cảnh

Đề yêu cầu xếp nhiều bộ rập quần nhất lên tấm vải 6000 × 1500 mm, khe 1 mm giữa các mảnh, xoay tự do, không lật, tối đa 2 phút mỗi bộ test. Line đề xuất 10 ý tưởng và bản brief HPFN-RUST năm tầng. Tài liệu này hợp nhất ý của Line, phản biện của Fable 5.2 (ngày 2026-12-04) và phần Claude kiểm lại ngày 2026-12-07. Bản phản biện đầy đủ của Fable nằm ở `.handoff/assets-2026-12-04/fable_review.md`.

## 1. Đề bài: điều gì quyết định điểm

### 1.1 Cách chấm

| Quy tắc | Hệ quả cho thiết kế |
|---|---|
| WA = L·W − n·A_bộ; xếp hạng theo tổng WA trên mọi file test | Thêm một bộ ở bất kỳ file nào thắng mọi lợi thế về tốc độ |
| Thời gian chạy chỉ phân hạng khi hai tổng WA lệch dưới 0,01 mm² | Hai đội chỉ hòa khi có cùng n trên mọi file; tốc độ là việc thứ yếu |
| Một vi phạm bất kỳ làm cả file thành n = 0, WA = L·W | Validator là mô-đun quan trọng nhất của hệ |
| Danh sách rỗng vẫn hợp lệ | Khi không bộ nào vừa, phải trả rỗng chứ không được lỗi |
| n là số set_id khác nhau; đề không ràng buộc vị trí của từng bộ | Mảnh của các bộ được xếp xen kẽ tự do; set_id chỉ là nhãn gán sau |
| Checker khớp phép xoay cộng dời, dung sai ε = 1e-6 mm, rồi kiểm trên bản khớp | Tọa độ output phải tính bằng f64 từ đỉnh gốc với đúng một cặp (θ, T) |

Quy đổi theo dataset (đã kiểm tra trên máy, script của Fable): 1 điểm phần trăm mật độ đáng khoảng 0,23 bộ mỗi file. 100 mm chiều dài vải bỏ phí đáng khoảng 0,30 bộ mỗi file. Một file không hợp lệ mất khoảng 7,65 triệu mm², tức 18 bộ trung vị.

### 1.2 Điểm mơ hồ trong đề

- Cách đo thời gian "sẽ công bố sau": wall hay CPU, bao nhiêu nhân, có tính I/O không. Nếu đo CPU time cộng dồn, solver 8 luồng chạy 115 s sẽ vượt 2 phút và mất trắng mọi file.
- Câu "toàn bộ sẽ giống nhau" có thể bị hiểu là mọi bộ phải cùng bố cục. Nếu đúng như vậy thì chỉ lát gạch thuần mới hợp lệ.
- Câu "thiếu 1 đỉnh coi như bộ đó không tính" mâu thuẫn với câu "một vi phạm là n = 0".
- Đề ghi đa giác train có 52 đến 75 đỉnh, nhưng dataset thật có 4 đến 96 đỉnh (đã kiểm tra trên máy).

## 2. Thể lệ: hệ quả chiến lược

### 2.1 Đề ngày 02/12 thuộc vòng nào

Điều 8 ghi vòng sơ loại (03/12 đến 20/12) là chấm ý tưởng và proposal. Đề vòng chung kết công bố lúc 08:00 ngày 26/12. Cách đọc hợp lý nhất là đề ngày 02/12 dùng cho vòng sơ loại, nên việc cần nộp trước 20/12 là proposal, chưa phải solver (tôi đoán, cần BTC xác nhận).

### 2.2 Điều 9: mã viết trước ngày thi

Điều 9.1 yêu cầu mọi dòng mã của sản phẩm chung kết được viết trong 24 giờ, trong repo mới tạo sau khi công bố đề. Điều 9.2 cho dùng mã có sẵn của đội chỉ khi mã đó đã công khai trước ngày khai mạc và được khai báo, và phần đó không được điểm sáng tạo, kỹ thuật. Điều 32 truất quyền thi nếu dùng "sản phẩm làm sẵn".

| Phương án | Nội dung | Đánh giá |
|---|---|---|
| O1 Prototype bỏ đi | Viết thử bây giờ để học và đo; không mang file nào vào chung kết | Hợp lệ; một mình nó không đủ vì viết lại engine nesting tốt trong 24 giờ là quá sức |
| O2 Công khai và khai báo | Đẩy mã tự viết lên repo public trước 26/12 | Phần đó mất điểm sáng tạo, kỹ thuật; lộ hướng đi cho đội khác |
| O3 Thư viện mã nguồn mở | Dùng sparrow (MIT) và jagua-rs (MPL-2.0), tự viết tầng trên trong 24 giờ | Điều 9.2 cho phép; khả thi trong 24 giờ |

Khuyến nghị: O3 kết hợp O1. Trước 20/12, đội viết prototype riêng tư để lấy số liệu cho proposal và tập dượt. Trong 24 giờ chung kết, đội tạo repo mới, khai báo hai thư viện, và gõ lại tầng của mình. Line cần xin BTC xác nhận cách làm này bằng văn bản.

### 2.3 Thang điểm giám khảo

Điều 15 chấm 100 điểm do giám khảo cho và không nhắc tới leaderboard WA. Tính khả thi (20), demo (15), thuyết trình (10) và AI có trách nhiệm (10) chiếm 55 điểm, không phụ thuộc WA. Brief gốc ghi "không dùng AI/ML" và chưa có demo, nên cần bổ sung như mục 5.7.

## 3. Số liệu dataset

Tất cả số dưới đây đo trên 1000 file train, ngày 2026-12-04 và kiểm lại ngày 2026-12-07 (đã kiểm tra trên máy).

| Đại lượng | Giá trị |
|---|---|
| Cận trên n_max = ⌊L·W / A_bộ⌋ | nhỏ nhất 6, trung vị 21, p90 36, lớn nhất 44 |
| Số mảnh mỗi bộ / số loại mảnh | 9 đến 40 (trung vị 25) / 6 đến 16 |
| Số đỉnh mỗi loại mảnh | trung vị 36, p90 81, lớn nhất 96; 27 % loại có tối đa 8 đỉnh |
| Loại mảnh có quantity = 1 | 28 % |
| Hình tròn / đa giác thuận chiều kim đồng hồ | 0 / 0 |
| Diện tích mảnh chia diện tích bao lồi | trung vị 0,889 |
| Mảnh lớn nhất chia mảnh nhỏ nhất (diện tích) | trung vị 153 lần |
| Mật độ cần để đạt n_max | nhỏ nhất 0,861, p10 0,947, trung vị 0,978 |
| Baseline xếp kệ theo hình chữ nhật bao (B0) | mật độ 0,651, tổng n = 15 109 |

Test ẩn có thể khác train: đề nói "các file đầu vào khác dùng khác đường viền hoặc khác khoảng giá trị". Solver phải chịu được hình tròn, đa giác 256 đỉnh và bộ rất nhỏ hoặc rất lớn.

## 4. Đánh giá 10 ý tưởng gốc

| Ý | Kết luận | Lý do |
|---|---|---|
| 1 Offset 0,5 + δ, nới tấm vải | KEEP, MODIFY | Toán đúng. Phải nối góc kiểu tròn hoặc miter: kiểu bevel mặc định của `geo` làm hai góc vuông đối nhau chỉ cách 0,71 mm. Phải bù container của jagua-rs (mục 5.3) |
| 2 Giản lược xuống 12 đến 20 đỉnh | MODIFY | Tiền đề 75 đến 256 đỉnh sai với dữ liệu. Giản lược mạnh tốn ước tính 0,5 đến 1,5 % diện tích. Dùng dung sai theo diện tích 0,1 đến 0,3 % và hình chính xác ở pha cuối |
| 3 Siêu khối tuần hoàn | MODIFY | Dùng ô "2 bộ trộn chung" để 28 % loại mảnh có quantity = 1 có bản sinh đôi xoay 180°. Phải xử lý phần dư: công thức k·⌊L/L_k⌋ mất 499 bộ trên 1000 file với k = 2 |
| 4 Khóa răng bằng trượt | KEEP, MODIFY | Khả thi không đơn điệu theo ΔX với hình lõm, nên tìm nhị phân có thể bỏ sót. Tính khoảng trượt chính xác, thử xen kẽ khối A và khối A xoay 180° |
| 5 Lát gạch rồi xếp phần dư | KEEP | Gộp vào vòng tìm n ở mục 5.4; mở dần 2, 3, 5 chu kỳ cuối |
| 6 NFP + BLF, cache NFP | DROP NFP, KEEP góc theo MBR | NFP cho hình lõm là hố thời gian trong 24 giờ. Chỉ 40 % mảnh lệch trục dưới 1°, nên chuẩn hóa góc theo hình chữ nhật bao nhỏ nhất là cần |
| 7 Tìm theo n + overlap minimization | KEEP, là động cơ chính | Tìm tăng dần từ nghiệm đã hợp lệ, không tìm nhị phân, vì một lần thử thất bại tốn trọn ngân sách |
| 8 Vi chỉnh góc liên tục | MERGE | Pha nén của sparrow đã có; chỉ cần bật xoay liên tục biên độ nhỏ ở cuối |
| 9 Big-first, lấp vùng lõm | KEEP thứ tự, DROP mô-đun riêng | Engine tách chồng lấn tự lấp chỗ lõm |
| 10 Anytime, đa luồng, dừng sớm, validator | KEEP validator, MODIFY phần còn lại | Dừng theo n_max chỉ nổ ở 5 trên 1000 file với mật độ 0,90. Đa luồng phụ thuộc cách đo thời gian |

## 5. Kiến trúc đề xuất: HPFN v2

### 5.1 Ba phương án

| Tiêu chí | A: tầng mỏng trên sparrow | B: engine riêng trên jagua-rs | C: tự viết toàn bộ |
|---|---|---|---|
| Phần đội tự viết | I/O, dựng instance, lát gạch, vòng tìm n, validator, dự đoán, demo | Như A, thêm bộ tách chồng lấn có ảnh tuần hoàn | Toàn bộ, gồm phát hiện va chạm |
| Mật độ kỳ vọng | Gần mức sparrow trong 100 s (chưa đo) | Cao hơn A nếu kịp tinh chỉnh | Thấp hơn A khoảng 5 đến 10 điểm (ước tính) |
| Rủi ro trong 24 giờ | Vừa | Cao | Rất cao |
| Điểm sáng tạo | Dựa vào tầng trên | Cao hơn | Cao nhất |

Chọn A, và chỉ mở sang B khi A đã chạy đủ từ đầu tới cuối. Mức tin cậy khoảng 65 % (đánh giá của Fable, Claude đồng ý). Ẩn số lớn nhất là thông lượng của sparrow với 400 đến 1200 mảnh trong 100 s.

### 5.2 Pipeline và ngân sách thời gian

```mermaid
flowchart LR
  A[Đọc JSON, chuẩn hóa] --> B[Nghiệm an toàn shelf]
  B --> C[Tối ưu ô 2 bộ]
  C --> D[Lát gạch, khóa răng]
  D --> E[Thêm bộ n+1]
  E --> F[Tách chồng lấn]
  F --> G{Validator f64}
  G -->|đạt| H[Lưu nghiệm tốt nhất]
  G -->|trượt| E
  H --> E
  H --> I[Ghi JSON trước hạn]
```

| Pha | Thời gian | Việc | Kết quả |
|---|---|---|---|
| P0 | 0 đến 0,5 s | Đọc input; chuẩn hóa góc theo hình chữ nhật bao; hình phình; cận trên; đặc trưng; n dự đoán | Dữ liệu loại mảnh |
| P1 | 0,5 đến 3 s | Xếp kệ theo hình chữ nhật bao, ghép cặp 0°/180°, bằng f64 tự viết | Nghiệm hợp lệ đầu tiên đã lưu |
| P2 | 3 đến 40 s | sparrow tối thiểu chiều dài cho ô 2 bộ; khóa răng; thử khối xoay 180°; xử lý phần dư | n0 hợp lệ |
| P3 | 40 đến 100 s | Nén trái; chèn một bộ vào đuôi; tách chồng lấn ở chiều dài cố định; lặp | n0 + 1, n0 + 2 nếu được |
| P4 | trước hạn `--deadline` | Ghi nghiệm hợp lệ tốt nhất | `placements.json` |

Chọn chế độ theo tổng số mảnh N = n·m:

- N dưới khoảng 200: bỏ P2, cho sparrow giải cả tấm ngay từ n dự đoán trừ 1.
- N từ 200 đến 1500: chạy pipeline như bảng trên.
- N rất lớn hoặc bộ rất nhỏ: lát gạch hai chiều bằng công thức, không tìm kiếm toàn tấm.

### 5.3 Biến đổi khe cắt và độ chính xác

Ý 1 của Line đúng: hai mảnh cách nhau ít nhất 1 mm khi và chỉ khi hai hình phình 0,5 mm không chồng nhau. Mảnh nằm trong tấm vải khi và chỉ khi hình phình nằm trong tấm vải nới 0,5 mm mỗi phía. Ba điểm phải làm đúng:

- Nối góc: đặt `LineJoin::Round` hoặc `Miter` tường minh. Tài liệu `geo` ghi Bevel là mặc định (read qua context7, 2026-12-07), và bevel không bao trọn đường phình chuẩn.
- Bù container của jagua-rs: thư viện phình mảnh và co container, mỗi bên nửa khe (read, `import.rs`, 2026-12-07). Muốn mảnh được chạm mép vải, khai container nới ra mỗi phía đúng bằng khe khai báo g', rồi để validator kiểm lại biên.
- Độ chính xác: jagua-rs dùng f32, độ phân giải khoảng 4,9e-4 mm ở tọa độ 6000 (theo Fable, chưa kiểm). Vì vậy khai khe g' = 1,01 mm làm điểm xuất phát (ước tính), rồi hạ dần theo thí nghiệm E2. Chi phí của biên này khoảng 0,016 % diện tích, không đáng tối ưu.

Một hàm `emit` duy nhất sinh tọa độ: Q = T + Rot(θ)·P bằng f64 từ đỉnh gốc. Validator và bộ ghi JSON dùng chung hàm này.

### 5.4 Vòng tìm n và luật dừng

Mỗi n là một bài strip packing: chiều cao 1500 (cộng phần bù), mỗi loại mảnh có số lượng n·q_t, khả thi khi chiều dài không quá 6000 (cộng phần bù). sparrow chỉ giải strip packing và nhận nghiệm khởi đầu (read, mã nguồn, 2026-12-04 theo Fable). Vòng lặp:

1. Tính cận trên hợp lệ n_ub và n dự đoán từ mô hình mật độ.
2. Lấy n_best từ P1, rồi từ P2.
3. Đặt mục tiêu n_best + 1; dừng nếu vượt n_ub hoặc luật dừng nổ.
4. Khởi đầu từ bố cục n_best đã nén trái, chèn một bộ vào chỗ ít chồng lấn nhất ở đuôi.
5. Chạy bộ tách ở chiều dài cố định tới khi hết va chạm hoặc hết ngân sách của lần thử.
6. Hết va chạm thì xuất f64 và chạy validator; đạt thì lưu và quay lại bước 3.
7. Tới hạn thì ghi nghiệm đang lưu.

Luật dừng, theo thứ tự ưu tiên:

- Hạn cứng theo đồng hồ thật, không theo số vòng lặp.
- n chạm cận trên hợp lệ.
- Mật độ cần cho bộ kế tiếp vượt mức solver từng đạt trên bộ tương tự, cộng 1,5 điểm.
- Chỉ số chồng lấn không giảm trong 15 đến 20 s, và một seed mới cũng thất bại.

Đội hiệu chỉnh các ngưỡng trên train sao cho mất không quá 0,1 % tổng số bộ.

### 5.5 Validator

Validator đọc lại chính chuỗi JSON sắp ghi và làm theo trình tự của checker:

- Đếm: mỗi set_id có đủ loại và đủ quantity; set_id nguyên, từ 1 tới n.
- Khớp cứng: trung bình đỉnh cộng phép quay số phức như checker; lệch tối đa 1e-7 mm (chặt hơn checker 10 lần).
- Nằm trong vải: mọi đỉnh của bản khớp trong [0, L] × [0, W], dung sai 0.
- Khe: khoảng cách đoạn với đoạn cho mọi cặp gần nhau, ngưỡng 1 + 1e-5 mm.
- Bao hàm: một đỉnh của mảnh này có nằm trong mảnh kia không. Phép đo khoảng cách biên bỏ sót ca hai mảnh lồng nhau.
- Hình tròn: công thức chính xác theo tâm và bán kính, không qua đa giác xấp xỉ.

Trượt validator thì không ghi nghiệm đó, mà giữ nghiệm hợp lệ trước. Chi phí ước tính vài chục mili giây với khoảng 400 mảnh.

### 5.6 Đa luồng theo cách đo thời gian

| Cách BTC đo | Kế hoạch |
|---|---|
| Wall time, máy có từ 4 nhân | Một luồng giữ chuỗi an toàn P1, P2; các luồng khác thử seed khác và n dự đoán khác |
| CPU time hoặc máy 1 nhân | Chạy tuần tự đúng thứ tự ưu tiên; bỏ đa seed |
| Chưa biết | Cờ `--threads` mặc định 1; dừng theo giá trị lớn hơn của wall time và CPU time |

### 5.7 Demo và thành phần AI cho giám khảo

- Trang xem bố cục: nạp JSON, chạy solver, xem SVG cập nhật theo thời gian, bảng n, WA, mật độ, báo cáo validator, nút tải output.
- So sánh với baseline B0 để quy ra lượng vải tiết kiệm mỗi tấm.
- Mô hình dự đoán mật độ: hồi quy nhỏ, giải thích được, học từ đặc trưng của bộ rập. Mô hình chọn n khởi đầu và hỗ trợ luật dừng. Giao diện ghi rõ kết quả cuối do bộ kiểm hình học quyết định.
- Đóng khung trung thực: tìm kiếm metaheuristic là AI cổ điển và là công cụ đúng cho bài hình học này.
- Công tắc "khóa canh sợi" chỉ cho xoay 0° và 180°, cùng tham số L, W, g, để chứng minh khả năng triển khai.
- AI có trách nhiệm: không dùng dữ liệu cá nhân và gắn nhãn phần do mô hình gợi ý. Người vận hành được ghim mảnh. Đội liệt kê giấy phép và nộp bản khai công cụ AI theo Điều 10.1.

Mô hình huấn luyện trước ngày thi cũng là "mã có sẵn" theo Điều 2.5. Đội cần huấn luyện lại trong 24 giờ hoặc công khai và khai báo.

## 6. Kế hoạch kiểm chứng

### 6.1 Chỉ số và baseline

| Chỉ số | Mục tiêu |
|---|---|
| Output qua validator riêng và qua checker của trang demo | 1000 trên 1000 |
| Tổng n trên 1000 file | Vượt baseline B2 ít nhất 1,5 % |
| Thời điểm có nghiệm hợp lệ đầu tiên | Dưới 3 s ở mọi file |
| Runtime p50, p95, max | max dưới hạn cứng với biên 10 s |
| Khe nhỏ nhất đo trên output | Luôn từ 1 + 1e-5 mm trở lên |
| Số lần crash hoặc treo | 0 |

Baseline: B0 xếp kệ (mật độ 0,651, đã đo); B1 heuristic `lbf` của jagua-rs lát gạch một bộ (chưa đo); B2 sparrow nguyên bản chạy 100 s trên cả tấm (chưa đo). Tầng của đội phải vượt B2 thì mới chứng minh được giá trị.

### 6.2 Thí nghiệm

| Mã | Câu hỏi | Cách làm |
|---|---|---|
| E1 | sparrow đạt mật độ bao nhiêu theo thời gian | 30 file phân tầng; ô 1, 2, 4 bộ ở 10, 30, 60 s; cả tấm ở 100 s; 1 và 3 luồng |
| E2 | Biên khe an toàn nhỏ nhất | Khe 1,000, 1,004, 1,01, 1,02; đo tỉ lệ qua validator và khe nhỏ nhất |
| E3 | Lát gạch rồi chèn có thắng giải cả tấm không | So theo nhóm N: dưới 200, 200 đến 500, trên 500 |
| E4 | Góc xoay và khóa răng | 4 góc chuẩn hóa, 8 góc, liên tục; khối A A so với A A xoay 180° |
| E5 | Giá của giản lược | Dung sai 0, 0,1 %, 1 %; đo tổng n |
| E6 | Luật dừng | Phân phối thời điểm cải thiện cuối; sai số của mô hình dự đoán |
| E7 | Ngoài phân phối train | Dữ liệu tự sinh: hình tròn, 256 đỉnh, tam giác, mảnh không vừa, bộ cực nhỏ |
| E8 | Validator có khớp checker không | Output thật cộng ca sát ngưỡng: khe 0,999998 và 1,000002, chạm mép, mảnh trong mảnh, mảnh bị lật |

Làm E1 và E8 trước. E1 cho con số mật độ thật để viết proposal. E8 cần trích checker JavaScript của trang demo ra chạy bằng Node làm oracle.

## 7. Rủi ro

| Hạng | Rủi ro | Hậu quả | Giảm thiểu |
|---|---|---|---|
| 1 | BTC đo CPU time hoặc máy chấm chậm | WA = L·W ở mọi file | Hỏi BTC; hai đồng hồ; cờ hạn dừng; đo thông lượng lúc khởi động; lưu nghiệm sớm |
| 2 | Output không hợp lệ | Mất khoảng 18 bộ mỗi file | Validator độc lập trên chuỗi JSON; đối chiếu checker; hiệu chỉnh khe ở E2 |
| 3 | Vi phạm Điều 9 hoặc Điều 32 | Trừ tới 30 điểm hoặc truất quyền | Xác nhận bằng văn bản; repo mới; commit mỗi 2 giờ; khai báo đủ |
| 4 | Đề chung kết khác hoặc test lệch train | Solver chuyên biệt gãy | Tham số hóa L, W, g; bộ stress E7; ba chế độ theo N |
| 5 | Ôm quá nhiều trong 24 giờ | Không có sản phẩm chạy | Kiến trúc A; giờ 4 có baseline đầu cuối, giờ 10 tích hợp engine, giờ 16 đóng băng solver |
| 6 | Điểm giám khảo không theo leaderboard | Thua dù WA tốt | Giao 1 đến 2 người cho demo và thuyết trình từ giờ đầu |
| 7 | Build lỗi ở máy thi (Rust 1.90, jagua-rs 2.0.0 mới) | Không chạy được | Ghim commit; `cargo vendor`; thử trên máy sạch |
| 8 | N tới khoảng 1200 mảnh làm bộ tách không kịp | Không thêm được bộ nào | Chọn chế độ theo N; mở dần đuôi |

## 8. Câu hỏi gửi BTC

Nhóm 1, chấm điểm và thời gian:

1. Thời gian chạy đo bằng wall time hay CPU time? Máy chấm có bao nhiêu nhân? Có được chạy đa luồng không?
2. Giới hạn 2 phút có tính khởi động chương trình, đọc input và ghi output không?
3. BTC chạy mã của đội, hay đội nộp file output? Ngôn ngữ, hệ điều hành và cách gọi chương trình là gì?
4. Xếp hạng chung theo tổng WA hay theo thứ hạng từng file? Tie-break dùng tổng thời gian hay thời gian từng file?
5. "Toàn bộ sẽ giống nhau" nghĩa là các bộ cùng thành phần, hay phải cùng bố cục hình học?
6. Bộ test ẩn có bao nhiêu file? Có hình tròn, đa giác tới 256 đỉnh, hay kích thước khác train không?
7. Đề ghi 52 đến 75 đỉnh mỗi đa giác, dataset có 4 đến 96 đỉnh. Con số nào mô tả bộ test?
8. "Thiếu 1 đỉnh coi như bộ đó không tính" là chỉ loại bộ đó, hay cả lời giải thành n = 0?

Nhóm 2, thể lệ:

1. Đề ngày 02/12 dùng cho vòng sơ loại, vòng chung kết, hay cả hai?
2. Thứ hạng WA được tính vào 100 điểm của Điều 15 như thế nào?
3. Đội được viết thử trước ngày thi rồi viết lại trong 24 giờ không? Dùng sparrow (MIT) và jagua-rs (MPL-2.0) có hợp lệ theo Điều 9.2 không?
4. Checker chính thức có bản chạy offline không? set_id có bắt buộc bắt đầu từ 1 và liên tục không?

## Quyết định và bước tiếp

| Việc | Ai làm | Trạng thái |
|---|---|---|
| Gửi 12 câu hỏi mục 8 cho BTC, xin trả lời bằng văn bản | Line | OPEN |
| Chốt kiến trúc A, chỉ mở B sau khi A chạy đầu cuối | Line | OPEN |
| Thí nghiệm E1: sparrow nguyên bản trên 30 file | Đội (prototype riêng tư) | OPEN |
| Thí nghiệm E8: trích checker của trang demo làm oracle | Đội | OPEN |
| Viết proposal vòng sơ loại với số liệu mục 3 và kết quả E1 | Line | OPEN |
| Phân công 1 đến 2 người cho demo, thuyết trình và bản khai AI | Line | OPEN |
| Quyết định công khai validator trước 26/12 hay không | Line | BLOCKED (chờ BTC trả lời câu 3 nhóm 2) |

## Nguồn

- Đề thi "02 - Đề thi IT Hackathon 2026.docx" và thể lệ "03 - Thể lệ IT Hackathon.docx", bản trích ở `.handoff/assets-2026-12-04/` (2026-12-04, đã kiểm tra trên máy).
- Dataset github.com/miqua2308/ITHackathon, 1000 file train; script `stats.py`, `spot.py` của Claude và `pieces.py`, `baseline.py`, `quant.py` của Fable (2026-12-04 và 2026-12-07, đã kiểm tra trên máy).
- Phản biện của Fable 5.2, `.handoff/assets-2026-12-04/fable_review.md` (2026-12-04, theo một nguồn, chưa kiểm; các điểm Claude kiểm lại được ghi riêng).
- github.com/JeroenGar/sparrow, `Cargo.toml`: phiên bản 0.3.0, MIT, Rust 1.90, ghim jagua-rs =2.0.0 (2026-12-07, read).
- github.com/JeroenGar/jagua-rs, `jagua-rs/Cargo.toml` (2.0.0, MPL-2.0) và `src/io/import.rs` (phình mảnh, co container mỗi bên nửa khe, tham số f32) (2026-12-07, read).
- docs.rs/geo, enum `LineJoin`: Bevel là mặc định, Miter, Round, qua context7 (2026-12-07, read).
- arXiv 2509.13329, bài báo sparrow: TROUSERS 91,73 % trong 20 phút, 3 luồng (2026-12-04, cited qua Fable).
- Trang demo it-hackathon-2026.vercel.app, checker JavaScript nhúng (2026-12-04, cited qua Fable).
