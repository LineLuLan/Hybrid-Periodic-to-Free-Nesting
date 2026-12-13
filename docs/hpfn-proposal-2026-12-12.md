# HPFN: đề xuất giải pháp xếp rập quần

2026-12-13 · Line · FINAL
> Mục đích: trình bày bài toán, ý tưởng giải, sản phẩm, công nghệ và cách đội chứng minh kết quả cho vòng loại IT Hackathon 2026.

## TL;DR

- HPFN (Hybrid Periodic-to-Free Nesting) giải một bài nhỏ rồi nhân lên. Thư viện sparrow xếp một họ ô 1 đến 4 bộ; đội dịch khít từng cặp ô, chọn dãy ô trộn bằng quy hoạch động và giải lại phần đuôi. Phần lát chỉ tìm kiếm trên ô tối đa 160 mảnh, và chỉ file dưới 300 mảnh mới được nén cả tấm, nên solver chạy được trên một laptop 8 nhân.
- AI "chưng cất thời gian" học ngoài giờ thi từ các lần chạy dài. Lúc thi, AI chọn cấu hình cho từng file trong dưới 0,1 s; validator f64 sửa và chặn mọi bộ lỗi trước khi ghi.
- Sản phẩm vòng loại là solver và web Rust chạy thật, chi phí hạ tầng 0 đồng, có hình bố cục và bảng validator. Chế độ xưởng (khóa canh sợi, tối thiểu chiều dài cuộn) được viết trong giờ chung kết. Mọi con số mật độ trong tài liệu là mục tiêu cho tới khi thí nghiệm E1 đo xong.

### Thuật ngữ

| Từ | Nghĩa trong tài liệu này |
|---|---|
| Bộ | Một chiếc quần: đủ mọi loại mảnh với đúng số lượng đề cho |
| Ô k bộ | Khối chứa k bộ hoàn chỉnh, xếp trong dải cao 1500 mm với chiều dài ngắn nhất |
| Dịch khít, bước lặp | Đẩy ô sau sát vào ô trước tới khi chỉ còn đúng khe 1 mm; khoảng dịch đó là bước lặp |
| Khởi động ấm | Bắt đầu tìm kiếm từ một nghiệm đã có, thay vì từ đầu |
| Chưng cất thời gian | Chạy dài ngoài giờ thi, rồi dạy một mô hình nhỏ chọn nhanh cấu hình tốt cho 2 phút thi |
| n_max | Cận trên số bộ của file, ⌊L·W / A_bộ⌋; solver dừng sớm khi đạt |
| Nf, Ne | Số bộ hợp lệ và số bộ vi phạm; Nf = N − Ne |
| sparrow, jagua-rs | Thư viện Rust mã nguồn mở xếp hình bất kỳ vào dải (MIT) và phát hiện va chạm (MPL-2.0) |
| B0, B1, B2 | Baseline so sánh: xếp kệ; sparrow nguyên bản cả tấm; HPFN không dùng sparrow |
| E1 đến E10 | Mã thí nghiệm ở mục 8 |

## 1. Bài toán và giá trị

Xưởng may cắt nhiều bộ quần từ một tấm vải. Mỗi bộ gồm nhiều mảnh rập có hình bất kỳ, kể cả lõm. Vải nằm giữa các mảnh là vải bỏ đi. Thêm được một bộ trên cùng tấm vải là bớt một phần vải, tiền vải và thời gian cắt cho mỗi sản phẩm.

Ràng buộc của bài theo đề:

- Tấm vải 6000 × 1500 mm. Các mảnh cách nhau ít nhất 1 mm, được chạm mép vải.
- Mảnh được xoay góc bất kỳ, không được lật.
- Mỗi bộ có tối đa 30 loại mảnh và 40 mảnh; mỗi đa giác 3 đến 256 đỉnh; có thể có hình tròn. Tập train hẹp hơn: 6 đến 16 loại, 4 đến 96 đỉnh, không có hình tròn.
- Output là tọa độ cuối của từng đỉnh, hoặc tâm với hình tròn. Thời hạn mỗi file là 2 phút.

Điểm của một file là diện tích vải thừa WA = L·W − Nf·A_bộ, với Nf là số bộ hợp lệ. Mục tiêu vì vậy là tối đa số bộ hợp lệ, và không bao giờ ghi ra bộ lỗi.

Đề còn vài chỗ chưa rõ, nên đội hỏi BTC và nhận trả lời ngày 2026-12-12:

| Câu hỏi | Trả lời của BTC | Đội làm theo |
|---|---|---|
| Đo 2 phút ở đâu, tính từ lúc nào | Đo trên chính web của đội, từ lúc bấm gửi file input tới lúc có file output; BTC không cấp máy chạy | Hạn dừng neo theo lúc server nhận file |
| Đội nộp gì | File output, link mã nguồn và web đã deploy | Web chạy liên tục, chi phí 0 đồng (mục 5) |
| Bộ vi phạm tính thế nào | Nf = N − Ne: chỉ loại bộ lỗi, không tính n = 0 cả file | Validator sửa theo bộ |
| WA bằng nhau thì sao | Xếp theo tổng WA; thời gian là tiêu chí chấm, không phải tie-break cuối | Vẫn dừng sớm khi số bộ hết tăng |

Phần lưu ý về ảnh bitmap của đề vẫn ghi "chỉ một vi phạm khe là lời giải bị tính n = 0", ngược với phần mô tả checker và trả lời của BTC. Phần xếp hạng của đề còn xếp hai WA bằng nhau theo thời gian chạy. Đội thiết kế an toàn cho cả hai cách hiểu: không ghi bộ lỗi, và ghi output ngay khi không còn cải thiện.

### Độ khó, đo trên dữ liệu

Số liệu dưới đây đo trên 1000 file train (đã kiểm tra trên máy, 2026-12-04 đến 2026-12-12).

| Đại lượng | Giá trị |
|---|---|
| Cận trên n_max = ⌊L·W / A_bộ⌋ | nhỏ nhất 6, trung vị 21, p90 36, lớn nhất 44 |
| Tổng số mảnh nếu đạt n_max | trung vị 483, p90 836, lớn nhất 1428 |
| Số mảnh trong một ô 4 bộ | lớn nhất 160 |
| Số đỉnh mỗi loại mảnh | trung vị 36, p90 81, lớn nhất 96 |
| Mật độ cần để đạt n_max | p10 0,947, trung vị 0,978 |
| Hình mảnh chỉ xuất hiện ở đúng một file | 11 279 trên 11 593 loại mảnh; không có hai file trùng bộ |
| Xếp kệ theo hình chữ nhật bao (baseline B0) | mật độ 0,651, tổng 15 109 bộ |

Mật độ 0,978 gần như không đạt được, nên số bộ thật nằm dưới n_max. Bài báo sparrow đạt 91,73 % trên bộ TROUSERS sau 20 phút với 3 luồng (cited). Trong 2 phút trên laptop, mức thực tế có lẽ là 0,80 đến 0,88 (tôi đoán, E1 sẽ đo). Mỗi điểm phần trăm mật độ đáng khoảng 0,23 bộ mỗi file (đã kiểm tra trên máy).

Hai số liệu định hình thiết kế, do reviewer tính trên cùng dataset với giả định mật độ ô 0,85 (theo một nguồn, chưa kiểm). Lát thuần một loại ô mất 2,6 % số bộ với ô 2 bộ và 7,8 % với ô 4 bộ, vì phần vải dư cuối tấm. Ô 1 bộ ngắn hơn đường kính mảnh lớn nhất ở 773 file, ô 2 bộ ở 174 file.

## 2. Ý tưởng cốt lõi

### Cấu trúc trước, sức máy sau

Đề có một đặc điểm lớn: N bộ giống hệt nhau trên một tấm. Một bố cục tốt vì vậy gần tuần hoàn. HPFN dùng đặc điểm này để thu nhỏ bài toán trước khi tìm kiếm:

1. Giải họ ô: sparrow xếp ô k bộ (k = 1 đến 4) vào dải cao 1500 mm, tối thiểu chiều dài. Chỉ giữ ô dài ít nhất 1,5 lần đường kính mảnh lớn nhất. Ô k + 1 khởi động ấm từ ô k.
2. Dịch khít từng cặp: mép ô có răng cưa. Với mỗi cặp ô, kể cả ô xoay 180°, đội tìm độ dịch nhỏ nhất còn giữ khe, ra bước lặp của cặp.
3. Lát trộn: quy hoạch động trên bước lặp chọn dãy ô có nhiều bộ nhất mà tổng chiều dài không quá 6000 mm. Dãy được phép xen kẽ ô A với ô A xoay 180°.
4. Giải đuôi: phần vải còn lại cuối tấm được giải như một dải tựa mép x = 6000, rồi dịch khít sang trái, nhắm thêm 1 hoặc 2 bộ.
5. Nén tự do: với file dưới 300 mảnh, sparrow nén cả tấm từ bố cục đã lát, nhắm n + 1.

Bộ cực nhỏ, khi ô 4 bộ vẫn ngắn hơn ngưỡng ở bước 1, đi nhánh lát hai chiều bằng công thức. Phần lát chỉ tìm kiếm trên tối đa 160 mảnh mỗi lần, trong khi một tấm đầy có trung vị 483 mảnh; chỉ file dưới 300 mảnh mới nén cả tấm. Nghiệm tốt đến từ hiểu bài toán, nên laptop cũng đủ sức.

### Điều làm HPFN khác

Ghép ô k bộ rồi chọn tổ hợp ô bằng quy hoạch động là hướng tự nhiên khi mọi bộ giống nhau, nên đội không coi riêng nó là điểm mới. Phần khác nằm ở các bước sau ô. Dịch khít đo bước lặp cho từng cặp ô, kể cả ô xoay 180°, nên răng cưa của ô này cài vào ô kia. Giải đuôi lấp phần vải cuối tấm; khởi động ấm và chưng cất thời gian dồn 2 phút vào đúng cấu hình; validator sửa theo bộ giữ mọi bộ hợp lệ còn lại.

### Chưng cất thời gian bằng AI

Lúc thi chỉ có 2 phút và vài nhân, nên chọn đúng cấu hình ngay từ đầu quyết định kết quả. Ngoài giờ thi, đội chạy dài nhiều cấu hình trên tập train: họ ô, tập góc, mức rút gọn hình, tham số nén của sparrow, cách chia thời gian.

Một mô hình nhỏ học từ các lần chạy đó. Lúc thi, mô hình đọc đặc trưng hình học của file và chọn 1 đến 2 cấu hình đáng chạy nhất. Chi tiết ở mục 4.

### Thêm nhân thì thêm bộ

Solver đọc số nhân vật lý của máy lúc khởi động và chia nhân theo pha (mục 3). Máy nhiều nhân hơn chạy thêm cấu hình và seed, rồi giữ nghiệm tốt nhất. Code không đổi; chỉ số bộ tăng theo sức máy.

```mermaid
flowchart LR
  A[Đọc và chuẩn hóa] --> B[AI chọn cấu hình]
  A --> S[Nghiệm an toàn]
  B --> C[Giải họ ô]
  C --> D[Dịch khít, lát trộn]
  D --> E[Giải đuôi]
  E --> F[Nén tự do]
  S --> G[Nghiệm tốt nhất]
  F --> G
  G --> H{Validator sửa theo bộ}
  H -->|đạt| I[Ghi JSON sớm]
```

## 3. Thiết kế giải thuật

### Các pha và ngân sách thời gian

Hạn dừng tính từ lúc server nhận request. Solver dừng chậm nhất ở giây 100, chừa 20 s cho upload, hàng đợi, ghi file và tải về. Một luồng canh giờ độc lập ghi nghiệm tốt nhất khi tới hạn, kể cả khi engine treo hoặc panic.

| Pha | Mốc thời gian | Việc | Kết quả |
|---|---|---|---|
| P0 | 0 đến 0,5 s | Đọc input; chuẩn hóa góc theo hình chữ nhật bao nhỏ nhất; hình rút gọn; đặc trưng, n_max; đo thông lượng máy; AI chọn cấu hình | Kế hoạch chạy |
| P1 | 0,5 đến 2 s | Xếp kệ ghép cặp 0°/180° và lát gạch bằng công thức, tính bằng f64 | Nghiệm hợp lệ đầu tiên |
| P2 | 2 đến khoảng 60 s | Giải họ ô song song trên các nhân; dịch khít từng cặp; lát trộn | Nghiệm tuần hoàn |
| P3 | Khoảng 60 đến 85 s | Giải đuôi, nhắm thêm 1 hoặc 2 bộ | n tăng |
| P4 | Đến giây 100 | Chỉ với file dưới 300 mảnh: nén tự do cả tấm. File lớn dồn thời gian này cho P3 | n tăng nếu được |
| P5 | Khi dừng | Ghi nghiệm hợp lệ tốt nhất | `placements.json` |

AI chỉnh mốc chuyển pha theo từng file. Với file dưới 300 mảnh, AI có thể chọn cấu hình "cả tấm": sparrow giải toàn bộ ngay sau P1.

### Tối ưu thuật toán

| Kỹ thuật | Tác dụng |
|---|---|
| Họ ô k bộ thay cho cả tấm | Bài tìm kiếm của phần lát chỉ còn tối đa 160 mảnh |
| Dịch khít bằng quét thô rồi tìm nhị phân | Quét độ dịch theo bước 2 mm, rồi tìm nhị phân trong từng khoảng khả thi. Với hình lõm, tính khả thi không đơn điệu theo độ dịch, nên chỉ tìm nhị phân có thể bỏ sót khe khóa răng sâu nhất |
| Lát trộn bằng quy hoạch động | Tối đa số bộ với tổng chiều dài không quá 6000 mm; tối đa 4 loại ô và 2 hướng, tức 64 cặp bước lặp |
| Giải đuôi tựa mép phải | Tận dụng phần vải dư cuối tấm, nơi lát thuần mất tới 7,8 % số bộ |
| Rút gọn đa giác khi tìm kiếm | Ít đỉnh hơn nên kiểm va chạm nhanh hơn. jagua-rs có sẵn tham số `poly_simpl_tolerance` (read, 2026-12-12). Validator luôn kiểm trên hình gốc |
| Khởi động ấm | Ô k + 1 bộ bắt đầu từ ô k bộ đã giải cộng một bộ; nén tự do bắt đầu từ bố cục đã lát |
| Hình rút gọn tính một lần | Các luồng đọc chung, không tính lại |
| Dừng sớm | n chạm n_max, hoặc chỉ số chồng lấn không giảm trong 15 s, thì ghi ngay. Người dùng nhận kết quả sớm hơn, và có lợi nếu WA hòa được xếp theo thời gian |

### Vòng tìm n

Mỗi giá trị n là một bài strip packing: chiều rộng 1500 mm, khả thi khi chiều dài không quá 6000 mm. HPFN tìm n tăng dần từ nghiệm đã hợp lệ. Mọi lần thử thất bại đều không làm mất nghiệm đang giữ.

1. Tính n_max; P1 cho n_best đầu tiên.
2. P2 cho nghiệm tuần hoàn; lưu nếu hơn n_best.
3. P3 và P4 nhắm n_best + 1.
4. Hết va chạm thì xuất f64 và chạy validator; đạt thì lưu và nâng mục tiêu.
5. Tới hạn hoặc dừng sớm thì ghi nghiệm đang lưu.

Mục tiêu kế tiếp có thêm một tín hiệu rẻ: nếu n bộ vừa xếp hết chiều dài ℓ, thì ⌊n · 6000 / ℓ⌋ là số bộ đáng thử tiếp. Solver lấy giá trị nhỏ hơn giữa tín hiệu này, n_max và dự đoán của AI.

### Chia nhân và đa luồng

sparrow đã chạy song song bên trong: mỗi lần chạy dùng `n_workers` luồng, mặc định 3. Bộ bench của sparrow chạy số lần song song bằng số nhân vật lý chia `n_workers` (read, 2026-12-13). Chạy quá số nhân làm mọi lần chạy chậm đi, nên HPFN giữ quy tắc: tổng luồng của mọi lần chạy không vượt số nhân vật lý.

| Pha | Cách chia trên máy 8 nhân | Lý do |
|---|---|---|
| P2, 15 s đầu | 7 lần chạy × 1 luồng: k = 1 đến 4, mỗi k vài seed; 1 nhân cho luồng canh giờ, validator và web | Lần chạy ngắn và độc lập, chia rộng cho nhiều lựa chọn nhất |
| P2, sau 15 s | Bỏ nửa cấu hình có bước lặp mỗi bộ kém nhất; nửa còn lại nhận 2 đến 3 luồng | Nhân dồn về cấu hình đang thắng |
| P3, P4 | 2 lần chạy × 3 luồng, khác seed hoặc khác tập góc | Giống cấu hình của bài báo sparrow |
| Dừng | Một cờ hủy chung khi đạt n_max hoặc tới hạn; nghiệm tốt nhất nằm ở BestStore | Không luồng nào chạy thừa |

Các lần chạy khác nhau ở k, tập góc, seed và mức rút gọn hình. Bắt đầu từ góc khác của tấm vải không thêm đa dạng: xoay cả sơ đồ 180° cho cùng nghiệm, còn lật gương thì bị cấm. Khi nhiều file chạy cùng lúc, mỗi file nhận phần nhân bằng nhau và giữ hạn riêng.

### Khe cắt và độ chính xác

Đội dùng đúng một cơ chế khe: trường `min_item_separation` trên instance của sparrow, đặt 1,01 mm. Theo README của sparrow, trường này nằm trên input instance, bỏ trống nghĩa là 0 (read, 2026-12-12). Đội không tự phình mảnh, vì phình thêm sẽ thành khe 2 mm và mất khoảng 0,7 bộ mỗi file (theo một nguồn, chưa kiểm).

- Mép vải: jagua-rs co container mỗi bên nửa khe (read, `import.rs`, 2026-12-07). Đội khai container nới ra để bù phần co, trừ đi 0,005 mm biên an toàn, rồi validator kiểm lại biên.
- Sai số f32: jagua-rs tính bằng f32, độ phân giải khoảng 4,9e-4 mm ở tọa độ 6000 (theo một nguồn, chưa kiểm). Khe 1,01 mm là điểm xuất phát; E2 thử hạ dần, và biên này chỉ tốn khoảng 0,016 % diện tích.
- Hình tròn: engine dùng đa giác ngoại tiếp, số cạnh theo bán kính để sai số dưới 0,01 mm. Validator dùng hình tròn thật.
- Dịch khít và validator đo khoảng cách f64 trên hình gốc, không qua engine.

Một hàm `emit` duy nhất sinh tọa độ Q = T + Rot(θ)·P bằng f64 từ đỉnh gốc. Validator và bộ ghi JSON dùng chung hàm này, in 10 chữ số thập phân.

### Validator

Validator đọc lại chính chuỗi JSON sắp ghi và làm theo trình tự của checker:

- Đếm: mỗi set_id có đủ loại và đủ số lượng; set_id nguyên, liên tục từ 1 tới n.
- Khớp cứng: trung bình đỉnh cộng phép quay số phức như checker; lệch tối đa 1e-7 mm, chặt hơn checker 10 lần.
- Nằm trong vải: mọi đỉnh của bản khớp trong [0, L] × [0, W].
- Khe: khoảng cách đoạn với đoạn cho mọi cặp ở ô lưới gần nhau, ngưỡng 1 + 1e-5 mm.
- Bao hàm: kiểm một đỉnh của mảnh này có nằm trong mảnh kia không, để bắt ca hai mảnh lồng nhau.
- Hình tròn: công thức chính xác theo tâm và bán kính.

Khi có vi phạm, validator sửa theo bộ. Nó bỏ bộ thiếu mảnh hoặc ra ngoài vải; với vi phạm khe, nó bỏ ít bộ nhất có thể, bộ xung đột nhiều nhất trước. Sau đó nó đánh số lại set_id và kiểm lại từ đầu. Nghiệm sau sửa được so với nghiệm đang giữ, nghiệm nào nhiều bộ hơn thì giữ.

Checker trên trang demo chỉ nhận góc 0°, 90°, 180° và 270° (đã kiểm tra trên máy, 2026-12-13), nên không dùng làm oracle cho xoay tự do. Validator vì vậy bám đúng văn bản đề, và E7 kiểm nó bằng bộ ca thử viết tay.

## 4. AI: chưng cất thời gian

AI ở đây làm việc thật: quyết định cách dùng 2 phút và vài nhân. Đội đo được AI thêm bao nhiêu bộ so với một cấu hình mặc định cố định.

- Cấu hình: họ ô k; tập góc (2, 4 hoặc 8 góc quanh trục chính, hoặc liên tục); mức rút gọn hình. Thêm `shrink_step`, tỉ lệ khám phá với nén của sparrow, số worker và mốc chuyển pha. Lưới tối đa 36 cấu hình.
- Dữ liệu: 200 đến 300 file train phân tầng theo số mảnh, chạy trên CPU máy mạnh của trường. GPU không cần, vì sparrow chỉ chạy CPU.
- Nhãn: nhãn liên tục ở cấp ô, là bước lặp trên mỗi bộ sau 20 đến 30 s. Nhãn số bộ nguyên chỉ lệch 0 đến 1 giữa các cấu hình, nên nhiễu lấn tín hiệu.
- Chuyển máy: thời gian chạy được quy đổi theo thông lượng đo ở P0, nên nhãn từ máy trường dùng được trên laptop.
- Đặc trưng: số mảnh mỗi bộ, số đỉnh, độ lõm (diện tích chia diện tích bao lồi), tỉ lệ dài rộng, phân bố diện tích mảnh, đường kính mảnh lớn nhất, n_max.
- Mô hình: LightGBM nhỏ, dự đoán bước lặp mỗi bộ cho từng cấu hình. Lúc thi, solver chạy các cấu hình có dự đoán tốt nhất, vừa với số nhân.
- Đánh giá: chia theo file, 80 % học và 20 % thử. E9 báo số bộ thêm được kèm khoảng tin cậy 95 %. Nếu AI không thắng, solver dùng bảng luật rút từ E3.
- Tái lập: pipeline sinh nhãn chạy lại được trong khoảng 3 giờ máy, để đội huấn luyện lại trong giờ thi chung kết nếu cần.

Mô hình xuất ra một file JSON; một bộ duyệt cây viết bằng Rust dự đoán trong dưới 0,1 s. Giao diện ghi rõ cấu hình do AI chọn, kèm độ tin cậy. Người dùng tắt được AI để so; kết quả cuối luôn do validator hình học quyết định.

## 5. Sản phẩm web

```mermaid
flowchart LR
  U[Trình duyệt] --> A[API axum]
  A --> J[Job id ngay]
  A --> R[Solver HPFN]
  R --> V[Validator f64]
  V --> S[SSE và polling]
  S --> U
  L[LLM cục bộ] --> A
```

- Máy chủ: server Rust chạy lâu trên laptop của đội, từ 8 nhân và 16 GB RAM. Mốc tham chiếu là laptop Ryzen 7 7840H, 8 nhân 16 luồng (đã kiểm tra trên máy). Máy cắm điện, tắt ngủ và tắt cập nhật tự động; laptop thứ hai của đội chạy cùng bản build để dự phòng.
- Đưa ra Internet: Tailscale Funnel cho một địa chỉ HTTPS cố định dạng `<tên máy>.<tên tailnet>.ts.net`, không cần mua tên miền. Funnel chỉ nghe cổng 443, 8443 hoặc 10000 và có giới hạn băng thông không chỉnh được (read, tài liệu Tailscale, 2026-12-12). Mỗi file input và output chỉ vài chục KB, nên giới hạn này không đáng kể (tôi đoán, E8 đo). Gói Personal miễn phí có Funnel (theo một nguồn, chưa kiểm).
- Dự phòng: Cloudflare Quick Tunnel, miễn phí và không cần tài khoản, nhưng URL đổi mỗi lần khởi động và có thể không hỗ trợ SSE (theo một nguồn, chưa kiểm). Khi chạy qua Quick Tunnel, trình duyệt dùng polling.
- Trang giới thiệu tĩnh trên GitHub Pages: link tới web, ảnh bố cục và video demo, vẫn mở được khi máy chủ tắt.

Toàn bộ hạ tầng có chi phí 0 đồng; đội chỉ dùng máy và mạng sẵn có. Đội đã loại ba cách tốn tiền:

| Cách | Vì sao không dùng |
|---|---|
| Cloudflare named tunnel | Cần một tên miền đã thêm vào Cloudflare (read, tài liệu Cloudflare Tunnel, 2026-12-12); tên miền phải mua |
| Hugging Face Spaces chạy Docker | Space có tính toán cần gói trả phí; gói CPU miễn phí chỉ còn cho Space tĩnh và có 2 vCPU (read, tài liệu Hugging Face Hub, 2026-12-12) |
| Hàm serverless như Vercel | Một job cần khoảng 100 s CPU trên nhiều nhân, vượt giới hạn gói miễn phí (tôi đoán) |

Web vòng loại có các tính năng sau:

- Gửi job: `POST /jobs` trả job id ngay. Trình duyệt nhận tiến độ qua SSE, có endpoint polling dự phòng, rồi tải JSON khi xong. Không có request nào chặn tới 100 s.
- Nhiều file một lúc: các file chạy đồng thời, chia đều nhân. Mỗi file giữ hạn 100 s tính từ lúc nhận, nên file sau không bị dồn hạn.
- Tiến độ: số bộ, pha và đồng hồ cập nhật mỗi 0,5 s.
- Kết quả: hình SVG theo đúng hệ tọa độ đề, bảng validator (Nf, Ne, WA, khe nhỏ nhất), nút tải JSON hoặc zip.

Ba tính năng dưới đây được viết trong giờ chung kết, cùng industrial mode:

- Xem xếp trực tiếp: server đẩy (loại, góc, dịch x, dịch y) của từng mảnh, không đẩy đỉnh. Trình duyệt vẽ bằng Canvas: ô được giải, được lát, rồi đuôi được lấp.
- Bảng tiết kiệm: so B0 với HPFN trên cùng file, quy ra mét vải và tiền vải mỗi tấm, mỗi tháng theo sản lượng người dùng nhập.
- Trợ lý ràng buộc: người dùng nói "khóa canh sợi, cuộn khổ 1500, 120 bộ"; mô hình ngôn ngữ chạy cục bộ chuyển câu đó thành tham số chạy. Trợ lý tắt trong lúc chạy có đo giờ.

### Competitive mode và industrial mode

Cùng một engine phục vụ hai mục tiêu. Web có công tắc chuyển giữa hai chế độ.

| | Competitive mode | Industrial mode |
|---|---|---|
| Mục tiêu | Nhiều bộ nhất trên một tấm, chấm theo WA | Tốn ít vải nhất cho đơn hàng, cắt được ngay |
| Khổ vải | Tấm cố định 6000 × 1500 mm | Cuộn vải: khổ cố định, tìm chiều dài ngắn nhất cho N bộ |
| Góc xoay | Tự do | Khóa canh sợi: chỉ 0° hoặc 180° |
| Thời gian | Cứng: dừng ở giây 100 | Mềm: người dùng chọn, vài phút tới qua đêm |
| Đầu ra | JSON cho checker | JSON và SVG; xuất cho máy cắt là hướng mở rộng |

Industrial mode gồm hai phần, viết trong giờ chung kết: khóa canh sợi và tối thiểu chiều dài cuộn. Cả hai dùng lại engine: sparrow nhận góc rời rạc như `{"mode":"discrete","angles":[0,180]}` và vốn giải strip packing (read, README sparrow, 2026-12-12). Ở xưởng, một sơ đồ cắt dùng lại cho hàng nghìn lớp vải, nên chạy lâu một lần là đáng.

## 6. Công nghệ, giấy phép và AI có trách nhiệm

### Công nghệ sử dụng

Phiên bản đọc từ crates.io, PyPI và upstream ngày 2026-12-12. axum, rayon, serde_json và clap đã kiểm tra trên máy; các phiên bản còn lại theo một nguồn, chưa kiểm.

| Thành phần | Công cụ | Giấy phép | Vai trò | Lúc dùng |
|---|---|---|---|---|
| Ngôn ngữ | Rust edition 2024, tối thiểu 1.90 | MIT/Apache-2.0 | Solver và server, một tiến trình | Runtime |
| Nesting | sparrow 0.3.0, git dependency ghim `rev` | MIT | Tách chồng lấn cho ô, đuôi, nén | Runtime |
| Va chạm | jagua-rs 2.0.0, feature `spp` | MPL-2.0 | Kiểm va chạm, khe, rút gọn hình; dùng nguyên | Runtime |
| Hình học | geo 0.34 (kéo theo jagua-rs); orient2d tự viết bằng f64 | MIT/Apache-2.0 | Validator f64 tự viết, đa giác ngoại tiếp hình tròn | Runtime |
| Chỉ mục không gian | Lưới đều tự viết | không áp dụng | Lọc cặp mảnh gần nhau cho validator và dịch khít | Runtime |
| JSON | serde 1.0.230, serde_json 1.0.157 | MIT/Apache-2.0 | Đọc input, ghi output 10 chữ số thập phân | Runtime |
| Song song, giờ | rayon 1.12.0, `std::thread`, `std::time::Instant`, `catch_unwind` | MIT/Apache-2.0 | Chạy cấu hình song song, luồng canh giờ | Runtime |
| CLI | clap 4.6.10 | MIT/Apache-2.0 | `--deadline`, `--threads`, `--config` | Runtime |
| Huấn luyện AI | Python 3.13, lightgbm 4.7.0, scikit-learn 1.10.0, pandas, numpy | MIT, BSD-3 | Sinh nhãn, học bộ chọn cấu hình, E9 | Ngoài giờ thi |
| Suy luận AI | `dump_model()` ra JSON, bộ duyệt cây tự viết bằng Rust | không áp dụng | Dự đoán dưới 0,1 s, không phụ thuộc thư viện native | Runtime |
| Web backend | axum 0.8.9, tokio 1.54, tower-http 0.7 | MIT | API job, SSE, polling, file tĩnh | Runtime |
| Frontend | HTML, JavaScript thuần, Canvas 2D, SVG | không áp dụng | Xem trực tiếp, kết quả, bảng tiết kiệm; không có bước build | Runtime |
| LLM (tùy chọn) | Ollama, mô hình Qwen3-4B (dự phòng Phi-4-mini) | MIT; Apache-2.0 | Trợ lý ràng buộc, chạy trên GPU của máy chủ | Runtime, viết ở chung kết |
| Đưa ra Internet | Tailscale Funnel; cloudflared Quick Tunnel dự phòng; GitHub Pages cho trang tĩnh | BSD-3-Clause; Apache-2.0 | URL công khai cố định, miễn phí | Runtime |
| Kiểm thử | `cargo test` | MIT/Apache-2.0 | Test validator, ca sát ngưỡng | Phát triển |
| Quy trình | git, một script `check` cục bộ (build, chạy 3 file mẫu, validator) | không áp dụng | Kiểm nhanh trước mỗi commit; không dùng CI | Phát triển |

Đội tránh mô hình ngôn ngữ có giấy phép riêng như Gemma, Llama và Qwen2.5-3B. Checker JavaScript của BTC chưa rõ giấy phép, nên chỉ chạy cục bộ để đối chiếu.

### AI có trách nhiệm và tuân thủ

- Dữ liệu: web không thu dữ liệu cá nhân. File tải lên bị xóa sau phiên.
- Bí mật của xưởng: hình rập không rời máy chủ của đội. Bộ chọn cấu hình và trợ lý đều chạy cục bộ.
- Gắn nhãn: mọi cấu hình do mô hình chọn và mọi tham số do trợ lý đề xuất đều có nhãn "AI đề xuất".
- An toàn: AI không bao giờ quyết định một nghiệm hợp lệ hay không. Validator hình học là cửa cuối.
- Khai báo: repo có `THIRD_PARTY.md` liệt kê thư viện, mô hình và giấy phép. Bản khai công cụ AI theo mẫu của BTC. Mã viết trước vòng chung kết được công khai và khai báo theo Điều 9.2, như mục 7.

## 7. Phần đội tự làm

Thư viện cho đội một động cơ tách chồng lấn. Mọi phần quyết định số bộ và chất lượng sản phẩm do đội viết.

| Thành phần | Đội tự làm |
|---|---|
| Họ ô, dịch khít từng cặp, lát trộn quy hoạch động, giải đuôi, nén tự do | Có |
| Bộ chọn cấu hình, lưới cấu hình, nhãn cấp ô, đánh giá E9 | Có |
| Validator f64 sửa theo bộ, bộ ca thử sát ngưỡng | Có |
| Chuẩn hóa input, hình tròn, xử lý khe và mép vải | Có |
| Nghiệm an toàn: xếp kệ và lát gạch bằng công thức | Có |
| Web, job bất đồng bộ, hình bố cục, bảng validator | Có |
| Tách chồng lấn và phát hiện va chạm | Không; dùng sparrow và jagua-rs |

### Kế hoạch theo Điều 9

Thể lệ yêu cầu sản phẩm chung kết kế thừa vòng loại, nhưng mọi dòng mã chung kết phải viết trong 24+ giờ ở một repo mới. Mã đội viết trước chỉ dùng được nếu đã công khai trước ngày khai mạc và được khai báo, và không được tính điểm sáng tạo, kỹ thuật. Đội làm như sau:

- Repo vòng loại được công khai trước ngày khai mạc, gắn tag cho commit cuối, kèm mô hình, nhãn và `THIRD_PARTY.md`.
- Ở chung kết, repo mới dùng repo vòng loại như một dependency ghim theo tag và khai báo là mã có sẵn. Phần này giữ sản phẩm chạy được nhưng không xin điểm.
- Phần xin điểm là phần viết trong 24+ giờ, liệt kê ở cột phải của bảng dưới.

| Vòng loại: viết và nộp | Chung kết: viết trong 24+ giờ |
|---|---|
| Solver P0 đến P5, chia nhân, luồng canh giờ | Yêu cầu "phát triển thêm" của BTC |
| Validator f64 sửa theo bộ, bộ ca thử | Industrial mode: khóa canh sợi, tối thiểu chiều dài cuộn |
| Web: gửi file, tiến độ, hình SVG, bảng validator, tải JSON | Xem xếp trực tiếp, bảng tiết kiệm, trợ lý ràng buộc |
| Harness đo, số đo E1 đến E10, ảnh bố cục thật | Một hướng mở rộng ở mục 9 |
| Bộ chọn cấu hình bản đầu và mô hình | Bộ chọn huấn luyện lại bằng nhãn mới |

## 8. Kiểm chứng

Mọi chỉ số dưới đây đo trên laptop tham chiếu 8 nhân.

| Chỉ số | Mục tiêu |
|---|---|
| Output qua validator chế độ checker và strict | Mọi file, Ne = 0 |
| Tổng số bộ trên 1000 file train | Vượt B1 ít nhất 2 % |
| Số bộ trên tập mẫu 50 file (set_000000, set_000020, …, set_000980) | Trung bình từ 85 % n_max trở lên |
| Thời gian từ lúc bấm gửi tới lúc có output, đo qua web thật | p95 dưới 110 s, max dưới 115 s |
| Thời điểm có nghiệm hợp lệ đầu tiên | Dưới 2 s ở mọi file |
| Khe nhỏ nhất đo trên output | Luôn từ 1 + 1e-5 mm trở lên |
| Số lần crash, treo hoặc web không phản hồi | 0 |

Ba baseline chạy trên cùng laptop. B0 là xếp kệ (mật độ 0,651, đã đo). B1 là sparrow nguyên bản trên cả tấm: harness của đội gọi sparrow với n tăng dần từ nghiệm kệ, giữ n lớn nhất có chiều dài không quá 6000 mm trong tổng 100 s. B2 là HPFN không dùng sparrow.

| Mã | Câu hỏi | Cách làm |
|---|---|---|
| E1 | Mật độ đạt được theo thời gian | Tập mẫu 50 file; ô 2 và 4 bộ ở 30 s, 60 s; B1 ở 100 s; báo số bộ và tỉ lệ so với n_max |
| E2 | Biên khe an toàn nhỏ nhất | Khe 1,000, 1,004, 1,01, 1,02; tỉ lệ qua validator |
| E3 | Họ ô nào thắng ở nhóm bộ nào | k = 1 đến 4 và lát trộn; theo số mảnh mỗi bộ |
| E4 | Mỗi bước thêm bao nhiêu bộ | Tắt từng bước: dịch khít, lát trộn, giải đuôi, nén tự do |
| E5 | Mức rút gọn hình tốt nhất | Tốc độ và mật độ theo `poly_simpl_tolerance` |
| E6 | Solver có gãy với input lạ không | Rập áo; chỉ hình tròn; trộn hình tròn và đa giác; hình rất lõm (sao, răng lược); 256 đỉnh; đỉnh thẳng hàng; tam giác; 30 loại mảnh; mảnh gần bằng khổ vải phải xoay góc lẻ; mảnh dài tới 5 m; bộ cực nhỏ; bộ không xếp được phải ra 0 bộ |
| E7 | Validator có đúng văn bản đề không | Bộ ca thử viết tay; output thật; khe 0,9999, 1,0 và 1,0000005 mm; ra ngoài mép 1e-7 và 1e-5 mm; mảnh lật; sai thứ tự đỉnh; thiếu đỉnh; bộ thiếu mảnh |
| E8 | Web có giữ hạn 2 phút không | Gửi từ một mạng khác: 1, 3 và 10 file cùng lúc; 10 file liên tiếp để đo giảm xung nhịp do nhiệt |
| E9 | AI có thêm bộ so với cấu hình mặc định không | 20 % file để riêng; số bộ, WA, khoảng tin cậy 95 % |
| E10 | Thêm nhân thêm bao nhiêu bộ | Cùng file; 4, 8 và 16 luồng; `n_workers` 1, 2 và 3 |

## 9. Hướng mở rộng

Các hướng dưới đây theo nghiệp vụ cắt may (tôi đoán). Dữ liệu và giao diện được tham số hóa sẵn cho chúng.

| Hướng mở rộng | Chuẩn bị trong thiết kế |
|---|---|
| Nhiều cỡ quần trong một sơ đồ | Input chứa nhiều loại bộ, mỗi loại có số lượng riêng |
| Xuất DXF hoặc HPGL cho máy cắt, kèm thứ tự cắt | Hàm `emit` đã sinh tọa độ f64 cuối cùng |
| Lỗi vải hoặc vùng cấm | Validator và container nhận thêm vùng cấm |
| Vải kẻ sọc hoặc caro phải khớp hoa văn | Vị trí đặt mảnh nhận thêm lưới bước |
| Nhiều tấm vải cho một đơn hàng | Bảng tiết kiệm đã tính số tấm theo sản lượng |
| Rập giấy chưa số hóa | Nhập DXF từ phần mềm rập; số hóa rập từ ảnh chụp có tờ A4 làm thước |

Đường lui: nếu không được dùng sparrow hoặc jagua-rs, nghiệm an toàn, lát gạch và nén trái do đội tự viết vẫn chạy đầu cuối (B2).

## 10. Rủi ro

| Rủi ro | Hậu quả | Giảm thiểu |
|---|---|---|
| Web vượt 2 phút do mạng, tunnel hoặc nhiều file cùng lúc | File đó bị tính WA = L·W | Job bất đồng bộ; hạn neo theo lúc nhận; chia nhân khi đồng thời; đo E8 |
| Máy chủ tắt, ngủ hoặc giảm xung do nhiệt lúc chấm | Mọi file chấm lúc đó hỏng hoặc kém | Cắm điện; tắt ngủ và cập nhật; kiểm tra sức khỏe; máy dự phòng |
| Engine treo hoặc panic | Mất nghiệm đang giữ | `catch_unwind`; luồng canh giờ độc lập ghi nghiệm tốt nhất |
| Output có bộ lỗi | Mất bộ đó | Validator strict sửa theo bộ trước mỗi lần ghi |
| Mã và mô hình viết trước bị tính là mã có sẵn theo Điều 9.2 | Không được điểm sáng tạo, kỹ thuật cho phần đó | Công khai và khai báo trước chung kết; pipeline nhãn tái lập trong khoảng 3 giờ máy |
| Lát trộn vẫn thua sparrow cả tấm ở file nhỏ | Mất vài bộ | Cấu hình "cả tấm" cho file dưới 300 mảnh; E1 và E4 quyết định |
| AI chọn sai cấu hình trên bộ lạ | Mất vài bộ | AI chỉ bật khi thắng trên phần thử; luôn chạy kèm cấu hình mặc định |
| Test chính thức lệch train | Solver gãy | Tham số hóa; xử lý hình tròn; bộ stress E6 |
| Đội khác dùng cùng hướng ô và quy hoạch động | Ý tưởng khó nổi bật | Dịch khít, giải đuôi, chưng cất thời gian; số đo thật trên tập mẫu 50 file |
| Chạy quá số nhân | Mọi lần chạy chậm, có thể ít bộ hơn | Tổng luồng không vượt số nhân vật lý; E10 đo |

## Nguồn

### Đề, dữ liệu và đánh giá

- Đề thi vòng loại và thể lệ IT Hackathon 2026, bản cập nhật, gồm Điều 2, Điều 8, Điều 9, Điều 15 và Điều 22 (2026-12-12, đã kiểm tra trên máy).
- Trả lời của BTC cho câu hỏi của đội (2026-12-12, theo một nguồn, chưa kiểm).
- Dataset github.com/miqua2308/ITHackathon, 1000 file train; script thống kê, đo số mảnh và độ lặp hình của đội (2026-12-04 đến 2026-12-12, đã kiểm tra trên máy).
- Đánh giá khả thi độc lập của reviewer Fable 5.2: hao hụt khi lát thuần, ô suy biến, chi phí khe 2 mm, Cloudflare Quick Tunnel (2026-12-12, theo một nguồn, chưa kiểm).

### Thư viện, bài báo và hạ tầng
- github.com/JeroenGar/sparrow và github.com/JeroenGar/jagua-rs: `Cargo.toml` (sparrow 0.3.0 MIT ghim jagua-rs =2.0.0 MPL-2.0) và `src/io/import.rs` (2026-12-07, read); README của sparrow về `min_item_separation` và chế độ góc, `lbf/src/config.rs` về `poly_simpl_tolerance` (2026-12-12, read).
- github.com/JeroenGar/sparrow, `src/config.rs` (`n_workers: 3`) và `cli/src/bench.rs` (số lần chạy song song = số nhân vật lý chia `n_workers`) (2026-12-13, read qua GitHub code search).
- crates.io API: axum 0.8.9, rayon 1.12.0, serde_json 1.0.157, clap 4.6.10 (2026-12-12, đã kiểm tra trên máy).
- arXiv 2509.13329, bài báo sparrow: TROUSERS 91,73 % trong 20 phút, 3 luồng (2026-12-04, cited).
- Trang demo it-hackathon-2026.vercel.app, checker JavaScript nhúng (2026-12-04, cited).
- tailscale.com/docs, trang Funnel: tên miền ts.net, cổng 443, 8443, 10000, giới hạn băng thông (2026-12-12, read qua context7).
- developers.cloudflare.com, Cloudflare Tunnel: Quick Tunnel dùng tên miền trycloudflare.com ngẫu nhiên; public hostname của tunnel nằm trong một zone DNS trên Cloudflare (2026-12-12, read qua context7).
- github.com/huggingface/hub-docs, `spaces-overview.md` và `spaces-gpus.md`: CPU Basic 2 vCPU 16 GB; Space Docker cần gói trả phí (2026-12-12, read qua context7).
