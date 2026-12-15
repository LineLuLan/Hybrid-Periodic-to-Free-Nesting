# HPFN: đề xuất giải pháp xếp rập quần

2026-12-15 · Line · REVIEW
> Mục đích: trình bày bài toán, cách giải, kết quả đo thật, sản phẩm và hướng phát triển của đội cho vòng loại IT Hackathon 2026. Bản này thay bản ngày 2026-12-12: mọi mục tiêu cũ được thay bằng số đo.

## TL;DR

- HPFN (Hybrid Periodic-to-Free Nesting) không xếp cả tấm vải một lần. Nó dùng sparrow xếp thật khít một "viên gạch" 1 đến 4 bộ, nhân đôi chu kỳ viên gạch hai lần, rồi chọn dãy viên gạch bằng quy hoạch động. Một validator f64 kiểm từng bộ trước khi ghi output.
- Trên 50 file mẫu, đo trên laptop chạy web: HPFN được 890 bộ (83,7 % trần n_max). Cùng 50 file và cùng bản build, sparrow xếp cả tấm được 848 bộ, xếp kệ được 711 bộ. HPFN thắng sparrow ở 33 file, hòa 17, không thua file nào. Không file nào có bộ lỗi (đã kiểm tra trên máy).
- Log thời điểm cho thấy pha cuối của bản cũ không bao giờ thêm bộ. Đội bỏ pha đó và dồn thời gian cho viên gạch. Thời gian trung bình giảm từ 108,6 s xuống 91,8 s mỗi file, số bộ tăng từ 887 lên 890 (đã kiểm tra trên máy).

### Thuật ngữ

| Từ | Nghĩa trong tài liệu này |
|---|---|
| Bộ | Một chiếc quần: đủ mọi loại mảnh với đúng số lượng đề cho |
| Viên gạch k bộ | Khối chứa k bộ hoàn chỉnh, xếp trong dải cao 1500 mm với chiều dài ngắn nhất |
| Nhân đôi chu kỳ | Đặt 2 bản của viên gạch sát nhau rồi cho sparrow nén tiếp, được viên gạch 2k bộ |
| n_max | Cận trên số bộ của file, ⌊L·W / A_bộ⌋ |
| Nf, Ne | Số bộ hợp lệ và số bộ vi phạm |
| B0, B1 | Baseline so sánh: xếp kệ; sparrow nguyên bản xếp cả tấm |
| sparrow, jagua-rs | Thư viện Rust mã nguồn mở: xếp hình bất kỳ vào dải (MIT) và phát hiện va chạm (MPL-2.0) |
| Laptop, máy hỗ trợ | Laptop chạy web và đo chính thức; máy hỗ trợ chỉ chạy bộ test lớn (mục 4) |

## 1. Bài toán, đúng theo đề

Xưởng may cắt nhiều bộ quần từ một tấm vải. Mỗi bộ gồm nhiều mảnh rập có hình bất kỳ, kể cả lõm. Vải nằm giữa các mảnh là vải bỏ đi. Thêm được một bộ trên cùng tấm vải là bớt tiền vải cho mỗi sản phẩm.

Ràng buộc của đề:

- Tấm vải 6000 × 1500 mm. Các mảnh cách nhau ít nhất 1 mm, được chạm mép vải.
- Mảnh được xoay góc bất kỳ, không được lật.
- Mỗi bộ có tối đa 30 loại mảnh và 40 mảnh; mỗi đa giác 3 đến 256 đỉnh; có thể có hình tròn.
- Output là tọa độ cuối của từng đỉnh, hoặc tâm với hình tròn. Thời hạn mỗi file là 2 phút.

Điểm của một file là diện tích vải thừa WA = L·W − Nf·A_bộ. Mục tiêu vì vậy là tối đa số bộ hợp lệ, và không bao giờ ghi ra bộ lỗi.

Đội hỏi BTC những chỗ đề chưa rõ và nhận trả lời ngày 2026-12-12:

| Câu hỏi | Trả lời của BTC | Đội làm theo |
|---|---|---|
| Đo 2 phút ở đâu | Trên chính web của đội, từ lúc bấm gửi file tới lúc có output; BTC không cấp máy | Web chạy trên laptop; hạn dừng tính từ lúc server nhận file |
| Bộ vi phạm tính thế nào | Nf = N − Ne: chỉ loại bộ lỗi | Validator kiểm và bỏ đúng bộ lỗi |
| WA bằng nhau thì sao | Thời gian là một tiêu chí chấm | Dừng ngay khi số bộ không còn tăng được (mục 3) |

### Input gồm những gì

Mỗi file input là một JSON:

| Trường | Nghĩa | Ví dụ ở set_000600 |
|---|---|---|
| `L`, `W` | Kích thước tấm vải (mm) | 6000 × 1500 |
| `pieces` | Danh sách loại mảnh của **một** bộ quần | 8 loại mảnh |
| `pieces[i].quantity` | Số mảnh loại đó trong một bộ | piece2 có 3 mảnh |
| `pieces[i].vertices` | Đỉnh đa giác `[x, y]` (mm), có thể lõm | piece2 có 73 đỉnh |

Một bộ ở set_000600 có 22 mảnh, tổng diện tích 0,243 m², nên n_max = 37 bộ. Hình dưới vẽ 8 loại mảnh của bộ đó, cùng tỉ lệ:

![8 loại mảnh của một bộ quần trong set_000600](assets-2026-12-14/input-600-pieces.png)

Thống kê trên 1000 file train (đã kiểm tra trên máy):

| Đại lượng | Giá trị |
|---|---|
| Loại mảnh mỗi bộ | 6 đến 16 |
| Số đỉnh mỗi loại mảnh | trung vị 36, lớn nhất 96 |
| n_max | nhỏ nhất 6, trung vị 21, lớn nhất 44 |
| Tổng số mảnh trên tấm khi đạt n_max | trung vị 483, lớn nhất 1428 |
| Mật độ cần để đạt n_max | trung vị 0,978 |

Mật độ 0,978 gần như không đạt được, nên số bộ thật luôn nằm dưới n_max. Bài báo sparrow đạt 91,73 % trên bộ TROUSERS sau 20 phút với 3 luồng (cited). Đề chỉ cho 2 phút, nên khoảng cách tới n_max là bình thường, không phải lỗi.

## 2. Baseline và cách đo

### Ba mốc so sánh

| Mốc | Là gì | Lấy từ đâu |
|---|---|---|
| n_max | Trần lý thuyết: diện tích tấm chia diện tích một bộ | Tính từ input |
| B0 xếp kệ | Bọc mỗi mảnh trong hình chữ nhật bao rồi xếp thành hàng | Đội tự viết; cũng là nghiệm an toàn của HPFN |
| B1 sparrow cả tấm | Gọi sparrow nguyên bản trên cả tấm, n tăng dần từ nghiệm kệ, giữ n lớn nhất vừa 6000 mm trong 100 s | sparrow mã nguồn mở (arXiv 2509.13329), harness của đội |

B1 là mốc quan trọng nhất. sparrow là thuật toán xếp hình mã nguồn mở mạnh nhất đội tìm được. Nếu HPFN không thắng B1 thì phần đội tự làm không có giá trị.

### Tập đo và máy đo

- Tập 50 file: set_000000, set_000020, …, set_000980 (cách 20 file lấy 1). Tập này chia hai nửa: 25 file "mẫu" để chọn cấu hình, 25 file "kiểm" để xác nhận lại.
- Laptop: AMD Ryzen 7 7840H, 8 nhân 16 luồng, 16 GB RAM. Đây là máy chạy web lúc chấm, nên mọi số đo chính thức lấy trên máy này.
- Máy hỗ trợ: Intel Core i9-12900K, 16 nhân (8 nhân hiệu năng cao, 8 nhân tiết kiệm), 24 luồng, 64 GB RAM, Windows 11. Máy này chỉ chạy bộ test lớn 500 đến 1000 file. Số đo của hai máy không cộng lẫn, vì máy hỗ trợ nhanh hơn.
- Mỗi file chạy tối đa 110 s, đúng như khi chạy trên web. Mọi output đều qua validator strict.

## 3. Giải pháp HPFN

### Ý tưởng: cấu trúc trước, sức máy sau

Đề có một đặc điểm lớn: N bộ giống hệt nhau trên một tấm. Một bố cục tốt vì vậy gần tuần hoàn. HPFN dùng đặc điểm này để thu bài toán 500 đến 1400 mảnh về bài toán vài chục mảnh, rồi dồn sức máy vào bài nhỏ.

```mermaid
flowchart LR
  A[Đọc input] --> B[Xếp kệ an toàn]
  A --> C[Giải viên gạch]
  C --> D[Nhân đôi chu kỳ]
  D --> E[Đo bước lặp]
  E --> F[Quy hoạch động lát]
  B --> G[Nghiệm tốt nhất]
  F --> G
  G --> H[Validator f64]
  H --> I[Ghi JSON]
```

1. **Nghiệm an toàn.** Trong vài giây đầu, solver xếp kệ để luôn có một output hợp lệ.
2. **Giải viên gạch.** sparrow xếp k bộ (k = 1 đến 4) vào dải cao 1500 mm, sao cho dải ngắn nhất.
3. **Nhân đôi chu kỳ.** Solver đặt 2 bản của viên gạch tốt nhất sát nhau, rồi cho sparrow nén tiếp từ vị trí đó. Làm 2 lần: k bộ thành 2k, rồi 4k. Ví dụ ở set_000020: viên 2 bộ dài 167,8 mm mỗi bộ, nhân đôi còn 166,4 mm, nhân đôi lần nữa còn 166,3 mm (đã kiểm tra trên máy).
4. **Đo bước lặp.** Với mỗi viên gạch, kể cả viên xoay 180°, solver đo khoảng cách nhỏ nhất giữa hai viên liền nhau mà vẫn giữ khe 1 mm.
5. **Lát.** Quy hoạch động chọn dãy viên gạch có nhiều bộ nhất mà tổng chiều dài không quá 6000 mm.
6. **Validator.** Bộ kiểm f64 xét đủ mảnh, nằm trong vải và khe từ 1 mm. Bộ nào lỗi thì bị bỏ, phần còn lại vẫn được ghi.

Vì sao nhân đôi có ích (tôi đoán): ở mép nối giữa hai bản sao, sparrow được đổi chỗ mảnh của cả hai bản. Mỗi bộ chỉ ngắn đi khoảng 1 %, nhưng nhân với 30 bộ thì đôi khi đủ chỗ cho thêm một bộ.

### Điều làm HPFN khác

Chia tấm thành khối lặp là hướng tự nhiên khi mọi bộ giống nhau, nên đội không coi riêng nó là điểm mới. Điểm mới nằm ở hai chỗ:

- **Nhân đôi chu kỳ:** viên gạch không bị cố định sau khi giải. Mỗi lần nhân đôi, sparrow nén lại cả mép nối, nên viên gạch lớn khít hơn viên gạch nhỏ ghép lại.
- **Chia thời gian theo số đo:** đội ghi lại thời điểm solver đạt từng mức số bộ, rồi chia lại 2 phút dựa trên log đó (mục dưới).

### Dùng 2 phút cho đúng chỗ

Bản đầu có thêm một pha "race": sau khi lát xong, sparrow thử xếp cả tấm với n + 1 bộ cho tới hết giờ. Log thời điểm trên 50 file cho thấy race **không thêm được bộ nào** ở bất kỳ file nào, qua 2 lần chạy. Mọi file đều đạt số bộ cuối cùng ngay khi lát xong, trung bình ở giây 71,3 (đã kiểm tra trên máy).

Đội bỏ race và dồn phần thời gian đó cho bước giải viên gạch: mỗi viên gạch được 35 s thay vì 25 s. Solver dừng ngay khi lát xong, không đợi hết giờ. Dừng theo một giờ cố định thì nguy hiểm: dừng cứng ở 70 s mất 164 bộ trên 50 file, vì nhiều file chưa lát xong.

### Validator

Validator đọc lại chính chuỗi JSON sắp ghi và làm theo trình tự của checker:

- Đếm: mỗi set_id có đủ loại và đủ số lượng mảnh.
- Khớp cứng: mỗi mảnh output phải là mảnh gốc sau đúng một phép xoay và một phép dời, sai lệch tối đa 1e-7 mm.
- Trong vải: mọi đỉnh nằm trong [0, L] × [0, W].
- Khe: khoảng cách giữa mọi cặp mảnh gần nhau từ 1 + 1e-5 mm trở lên; bắt cả ca mảnh nằm trong mảnh.

Tọa độ được tính một lần bằng f64 từ đỉnh gốc, và validator kiểm đúng chuỗi sẽ ghi ra file.

## 4. Kết quả đo

### 50 file trên laptop

Các dòng B1, "nhân đôi có race" và "bản nộp" chạy cùng bản build, liền nhau trong đêm 2026-12-15, khi laptop không chạy ứng dụng nặng nào khác. Dòng "không nhân đôi" đo ngày 2026-12-13 và 14 bằng bản build trước.

| Cách | Số bộ | Tỉ lệ so với n_max (1063) | Thời gian TB mỗi file |
|---|---|---|---|
| B0 xếp kệ | 711 | 66,9 % | dưới 2 s |
| B1 sparrow cả tấm | 848 | 79,8 % | 98,6 s |
| HPFN không nhân đôi | 877 | 82,5 % | 100 s |
| HPFN nhân đôi, có race | 887 | 83,4 % | 108,6 s |
| **HPFN bản nộp: nhân đôi, bỏ race, viên gạch 35 s** | **890** | **83,7 %** | **91,8 s (chậm nhất 99,7 s)** |

- So với B1: hơn 42 bộ (+5,0 %). So từng file: thắng 33, hòa 17, thua 0.
- So với B0: hơn 179 bộ (+25,2 %).
- So với bản có race: hơn 3 bộ (thắng 6, hòa 41, thua 3) và nhanh hơn 16,8 s mỗi file (−15 %).
- Cả 150 output của 3 lượt chạy đêm 2026-12-15 đều qua validator strict, Ne = 0 (đã kiểm tra trên máy).

### Nhân đôi có thật sự giúp không

So từng file trên 25 file kiểm, bản nhân đôi thắng 7 file, hòa 18 file, thua 0 file so với bản không nhân đôi. Xác suất có kết quả đó do may rủi là 1,6 % (kiểm định dấu, đã kiểm tra trên máy). Chạy lại cùng một cấu hình chỉ lệch khoảng 2 bộ trên 25 file.

### Hình: cùng một file, hai cách xếp

B1 xếp cả tấm set_000600 được 29 bộ, mật độ 78,2 %. Các mảnh nằm lộn xộn, để lại khe trống giữa các mảnh lớn.

![B1 sparrow xếp cả tấm: 29 bộ](assets-2026-12-15/layout-600-b1.png)

HPFN bản nộp được 32 bộ, mật độ 86,3 %. Các mảnh lớn đứng thành cột lặp lại, mảnh nhỏ nằm trong khe giữa chúng. Dải trắng ở mép phải là phần vải không đủ cho thêm một viên gạch.

![HPFN bản nộp: 32 bộ](assets-2026-12-15/layout-600-contest.png)

### 500 file trên máy hỗ trợ

Shard 0 gồm 500 file (mọi file có số thứ tự chẵn), chạy bản HPFN không nhân đôi trên máy hỗ trợ:

| Cách | Số bộ | Tỉ lệ so với n_max (11 174) |
|---|---|---|
| B0 xếp kệ | 7 479 | 66,9 % |
| HPFN không nhân đôi | 9 350 | 83,7 % |

Cả 500 output qua validator strict trên laptop (đã kiểm tra trên máy). Không file nào đạt n_max: 15 file thiếu 1 bộ, đa số thiếu 2 đến 4 bộ. File nhỏ (n_max đến 15) đạt 82,6 %, file lớn (n_max trên 35) đạt 84,4 %.

### Những ý đã đo nhưng không giúp

| Ý | Kết quả đo | Lý do (tôi đoán) |
|---|---|---|
| Dịch khít cài răng cưa giữa các viên gạch | Có và không có cùng 449 bộ trên 25 file | Mép viên gạch gần thẳng, bước lặp chỉ dài hơn viên khoảng 1 mm |
| Nén tự do cả tấm sau khi lát | 0 file thêm bộ | 110 s không đủ để nén vài trăm mảnh |
| Race: thử n + 1 bộ trên cả tấm | 0 file thêm bộ trên 50 file | Như trên; đã bỏ ở bản nộp |
| Bóp viên gạch cho vừa thêm 1 bộ | Được nhận 0 lần khi đã nhân đôi | Nhân đôi đã lấy hết phần dư |
| Chọn cấu hình riêng cho từng file | Chọn đúng cấu hình tốt nhất cho mọi file chỉ thêm 2 bộ trên 25 file mẫu, 0 bộ trên 25 file kiểm | Các cấu hình cho kết quả gần như nhau |

Đội giữ bảng này vì nó cho biết đâu là giới hạn thật của cách làm. Mỗi file còn thiếu 2 đến 7 bộ so với n_max. Phần thiếu nằm bên trong viên gạch, mật độ 0,79 đến 0,88, không nằm ở cuối tấm.

## 5. Dữ liệu và công cụ AI

Solver vòng loại không chứa mô hình học máy. sparrow là tìm kiếm metaheuristic, và đó là công cụ đúng cho bài hình học này.

- Đội chọn cấu hình bằng số đo: log thời điểm của 50 file qua 5 lượt chạy, cộng 500 file trên máy hỗ trợ. Kết quả là bỏ race và dồn thời gian cho viên gạch (mục 3).
- Bộ chọn cấu hình riêng cho từng file chỉ thêm tối đa 2 bộ trên 25 file, nên đội không làm.
- Input chỉ có hình học rập, không có dữ liệu cá nhân.
- Đội dùng trợ lý AI khi viết mã và tài liệu. Đội khai phạm vi và mục đích theo mẫu của BTC.

## 6. Sản phẩm web

```mermaid
flowchart LR
  U[Trình duyệt] --> A[API axum]
  A --> J[Job id ngay]
  A --> R[Solver HPFN]
  R --> V[Validator f64]
  V --> S[Tiến độ và kết quả]
  S --> U
```

- Máy chủ: server Rust chạy trên laptop của đội. Máy cắm điện, tắt chế độ ngủ, và không chạy ứng dụng nặng khác trong giờ chấm.
- Đưa ra Internet: Tailscale Funnel cho một địa chỉ HTTPS cố định dạng `<tên máy>.<tên tailnet>.ts.net`, miễn phí, không cần mua tên miền (read, tài liệu Tailscale, 2026-12-12).
- Gửi job: `POST /jobs` trả job id ngay, trình duyệt theo dõi tiến độ rồi tải JSON khi xong. Không có request nào bị chặn tới 100 s.
- Kết quả: hình SVG theo đúng hệ tọa độ đề, bảng validator (Nf, Ne, WA, khe nhỏ nhất), nút tải JSON.
- Chi phí hạ tầng 0 đồng: đội chỉ dùng máy và mạng sẵn có.

## 7. Công nghệ và phần đội tự làm

| Thành phần | Công cụ | Giấy phép |
|---|---|---|
| Ngôn ngữ | Rust edition 2024 | MIT/Apache-2.0 |
| Xếp hình | sparrow 0.3.0, ghim theo commit | MIT |
| Va chạm | jagua-rs 2.0.0 | MPL-2.0 |
| Web | axum, tokio, tower-http; HTML và JavaScript thuần | MIT |
| Build | LTO, codegen-units = 1; bản cho máy hỗ trợ dùng tập lệnh x86-64-v3 | không áp dụng |
| Kiểm thử | `cargo test --release`, 161 test; validator strict trên mọi output | MIT/Apache-2.0 |

| Thành phần | Đội tự làm |
|---|---|
| Viên gạch, nhân đôi chu kỳ, đo bước lặp, lát bằng quy hoạch động | Có |
| Chia thời gian theo log, dừng khi lát xong | Có |
| Validator f64, nghiệm an toàn xếp kệ | Có |
| Web, job bất đồng bộ, hình bố cục, bảng validator | Có |
| Bộ đo: chạy theo shard, log thời điểm, so từng file, kiểm định dấu | Có |
| Tách chồng lấn và phát hiện va chạm | Không; dùng sparrow và jagua-rs |

Thể lệ yêu cầu mã chung kết viết trong 24+ giờ ở repo mới. Repo vòng loại được công khai trước ngày khai mạc và gắn tag. Ở chung kết, đội dùng nó như mã có sẵn đã khai báo, và chỉ xin điểm cho phần viết mới.

## 8. Rủi ro

| Rủi ro | Hậu quả | Giảm thiểu |
|---|---|---|
| Laptop chạy thêm ứng dụng nặng lúc chấm | Ít bộ hơn: cùng cấu hình được 882 bộ lúc laptop chạy game, 887 bộ lúc rảnh (đã kiểm tra trên máy; nguyên nhân là tải máy, tôi đoán) | Chỉ chạy server trong giờ chấm; cắm điện, tắt ngủ |
| Web vượt 2 phút do mạng hoặc nhiều file cùng lúc | File đó bị tính WA = L·W | Solver chậm nhất ở 100 s, hạn cứng 110 s; job bất đồng bộ; đo qua web thật trước ngày nộp |
| Output có bộ lỗi | Mất bộ đó | Validator strict trước mỗi lần ghi |
| Test chính thức khác train (hình tròn, 256 đỉnh) | Solver gãy | Hình tròn có mã riêng trong validator; bộ test lạ trước ngày nộp |
| Đội khác cũng chia khối lặp | Ý tưởng khó nổi bật | Nhân đôi chu kỳ và chia thời gian theo log, có số đo và kiểm định |

## 9. Hướng phát triển

| Hướng | Nhắm vào | Lợi ích (tôi đoán) |
|---|---|---|
| Giải lại đoạn cuối tấm | Phần đuôi: ở 14 trên 25 file mẫu, đuôi dài từ nửa bộ trở lên | +3 đến +8 bộ trên 25 file |
| Ghép cặp mảnh ống quần trước khi xếp | Khe hình nêm giữa các ống quần | Chưa ước được |
| Chế độ xưởng: khóa canh sợi, cuộn vải dài | Nhu cầu thật của xưởng may | Dùng lại engine; sparrow nhận góc rời rạc |

## Nguồn

### Đề, dữ liệu và số đo

- Đề thi vòng loại và thể lệ IT Hackathon 2026, bản cập nhật (2026-12-12, đã kiểm tra trên máy).
- Trả lời của BTC cho câu hỏi của đội (2026-12-12, theo một nguồn, chưa kiểm).
- Dataset github.com/miqua2308/ITHackathon, 1000 file train (2026-12-04, đã kiểm tra trên máy).
- `results/f1_contest.csv`, `results/f2_x9_race.csv`, `results/f3_b1_sparrow.csv`: bản nộp, bản có race và B1 trên 50 file, chạy đêm 2026-12-15 (đã kiểm tra trên máy).
- `results/t1_x9_110.csv`, `results/t2_x9_r0_dbl20.csv`, `results/t3_x9_r0_cell35.csv`: các lượt chọn cấu hình, log thời điểm 50 file (2026-12-14 đến 2026-12-15, đã kiểm tra trên máy).
- `results/x*.csv`, `results/c_*.csv`: so cấu hình trên 25 file mẫu và 25 file kiểm (2026-12-13 đến 2026-12-14, đã kiểm tra trên máy).
- `results/school/shard0-x1_ab_pitch/`: 500 file trên máy hỗ trợ (2026-12-14, đã kiểm tra trên máy).

### Thư viện, bài báo và hạ tầng

- github.com/JeroenGar/sparrow, README: tùy chọn CLI, build tối ưu theo CPU (2026-12-14, read).
- arXiv 2509.13329, bài báo sparrow: TROUSERS 91,73 % trong 20 phút, 3 luồng (2026-12-04, cited).
- github.com/JeroenGar/jagua-rs: giấy phép MPL-2.0, `min_item_separation` (2026-12-07, read).
- tailscale.com/docs, trang Funnel: tên miền ts.net, cổng 443, 8443, 10000 (2026-12-12, read qua context7).
