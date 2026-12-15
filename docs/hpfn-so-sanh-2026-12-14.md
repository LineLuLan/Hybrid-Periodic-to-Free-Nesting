# HPFN: ý tưởng cũ và cách đang làm

2026-12-14 · Line · DRAFT

## TL;DR
- HPFN không xếp cả tấm vải một lần. Nó xếp kỹ một khối nhỏ vài bộ, rồi lặp khối đó dọc tấm vải. Trên 25 file mẫu, cách này được 453 bộ, sparrow xếp cả tấm được 433, xếp kệ được 359 (đã kiểm tra trên máy).
- Kỹ thuật mới thắng rõ nhất là nhân đôi chu kỳ: ghép 2 bản của khối rồi nén lại. Trên 25 file kiểm chứng, nó hơn bản không nhân đôi ở 7 file và không thua file nào (đã kiểm tra trên máy).
- Ba ý trong proposal đã đo mà không thêm bộ nào: dịch khít răng cưa, nén tự do cả tấm, AI chọn cấu hình. Proposal cần đổi điểm nhấn trước khi nộp ngày 20/12.

## Bối cảnh

Tài liệu này giải thích cho Line ba điều: input của đề gồm những gì, HPFN đang chạy ra sao, và cách làm hiện tại khác ý tưởng ban đầu ở đâu. Mọi số liệu lấy từ các lần chạy ngày 13 và 14/12 trên laptop Ryzen 7 7840H. Mỗi file chạy 100 s, giống giới hạn của đề.

## Input của đề

Mỗi file input là một JSON gồm 3 phần:

| Trường | Nghĩa | Ví dụ ở set_000600 |
|---|---|---|
| `L`, `W` | Kích thước tấm vải (mm) | 6000 × 1500 |
| `pieces` | Danh sách loại mảnh của **một** bộ quần | 8 loại mảnh |
| `pieces[i].quantity` | Số mảnh loại đó trong một bộ | piece2 có 3 mảnh, piece6 có 4 mảnh |
| `pieces[i].vertices` | Đỉnh đa giác `[x, y]` (mm), có thể lõm | piece2 có 73 đỉnh |

Một bộ ở set_000600 có 22 mảnh, tổng diện tích 0,243 m². Vì vậy tấm vải chứa tối đa n_max = ⌊9 / 0,243⌋ = 37 bộ (đã kiểm tra trên máy). Hình dưới vẽ 8 loại mảnh của một bộ, cùng tỉ lệ:

![8 loại mảnh của một bộ quần trong set_000600](assets-2026-12-14/input-600-pieces.png)

Output là tọa độ cuối của từng đỉnh, mỗi mảnh gắn `set_id`. Điểm của file là diện tích vải thừa, nên mục tiêu là xếp được nhiều bộ đủ mảnh nhất mà không vi phạm khe 1 mm.

Số liệu trên toàn bộ 1000 file train (đã kiểm tra trên máy):

| Đại lượng | Giá trị |
|---|---|
| Loại mảnh mỗi bộ | 6 đến 16 |
| Số đỉnh mỗi loại mảnh | trung vị 36, lớn nhất 96 |
| n_max | nhỏ nhất 6, trung vị 21, lớn nhất 44 |
| Tổng số mảnh trên tấm khi đạt n_max | trung vị 483, lớn nhất 1428 |
| Mật độ cần để đạt n_max | trung vị 0,978, gần như không thể đạt |

## Nhìn bằng hình: cùng một file, hai cách xếp

Sparrow xếp cả tấm (cách A) được 29 bộ, mật độ 78,2 %. Các mảnh nằm lộn xộn, nhiều mảnh nhỏ tụ thành đám, để lại khe trống giữa các mảnh lớn.

![Sparrow xếp cả tấm: 29 bộ](assets-2026-12-14/layout-600-x2_a.png)

HPFN với nhân đôi chu kỳ được 32 bộ, mật độ 86,3 %. Các mảnh lớn đứng thành từng cột lặp lại, mảnh nhỏ được nhét vào khe giữa các mảnh lớn. Dải trắng mỏng ở mép phải là phần vải không đủ cho thêm một khối.

![HPFN nhân đôi chu kỳ: 32 bộ](assets-2026-12-14/layout-600-x9_dbl2.png)

Cũng trên file này, xếp kệ được 23 bộ và HPFN không nhân đôi được 31 bộ (đã kiểm tra trên máy).

## Bốn cách so với nhau

| | Xếp kệ (B0) | Sparrow cả tấm (A) | Proposal ngày 12/12 | HPFN hiện tại |
|---|---|---|---|---|
| Ý chính | Bọc mỗi mảnh trong hình chữ nhật rồi xếp thành hàng | Một bài toán lớn: nhét n bộ vào tấm, tăng n dần | Giải khối nhỏ, cài răng cưa giữa các khối, giải đuôi, nén cả tấm, AI chọn cấu hình | Giải khối nhỏ, nhân đôi chu kỳ, lát bằng quy hoạch động |
| Bài toán tìm kiếm | Không tìm kiếm | Tới 1428 mảnh một lần | Tối đa 160 mảnh một lần | Khối 1 đến 4 bộ, nhân đôi lên tới 4 lần số bộ đó |
| 25 file mẫu, tổng bộ | 359 | 433 | Chưa có số đo | 453 |
| Tỉ lệ so với n_max (541) | 66 % | 80 % | Mục tiêu 85 % | 83,1 % |

## Core kỹ thuật hiện tại

```mermaid
flowchart LR
  A[Đọc input] --> B[Xếp kệ an toàn]
  A --> C[Giải khối 1-4 bộ]
  C --> D[Nhân đôi chu kỳ]
  D --> E[Đo bước lặp]
  E --> F[Quy hoạch động lát]
  B --> G[Nghiệm tốt nhất]
  F --> G
  G --> H[Validator f64]
  H --> I[Ghi JSON]
```

1. **Nghiệm an toàn.** Trong vài giây đầu, solver xếp kệ để luôn có một output hợp lệ, kể cả khi các bước sau gặp lỗi.
2. **Giải khối.** Sparrow xếp k bộ (k = 1 đến 4) vào một dải cao 1500 mm, sao cho dải ngắn nhất. Khối là một "viên gạch" chứa k bộ đủ mảnh.
3. **Nhân đôi chu kỳ.** Solver lấy khối tốt nhất, đặt 2 bản sát nhau, rồi cho sparrow nén tiếp từ vị trí đó. Lặp 2 lần: khối k bộ thành 2k, rồi 4k. Ví dụ ở file kiểm chứng đầu tiên: khối 2 bộ dài 167,8 mm mỗi bộ, khối 4 bộ còn 166,4 mm, khối 8 bộ còn 166,3 mm (đã kiểm tra trên máy).
4. **Đo bước lặp.** Với mỗi khối, kể cả khối xoay 180°, solver đo khoảng cách nhỏ nhất giữa hai khối liền nhau mà vẫn giữ khe 1 mm.
5. **Lát.** Quy hoạch động chọn dãy khối có nhiều bộ nhất mà tổng chiều dài không quá 6000 mm. Dãy được trộn nhiều loại khối.
6. **Validator.** Mọi output đi qua bộ kiểm f64: đủ mảnh, trong vải, khe từ 1 mm. Bộ nào lỗi thì bị bỏ, phần còn lại vẫn được ghi.

Vì sao nhân đôi có ích (tôi đoán): ở mép nối giữa hai bản sao, sparrow được tự do đổi chỗ mảnh của cả hai bản. Mỗi bộ chỉ ngắn đi khoảng 1 %, nhưng nhân với 30 bộ thì đôi khi đủ chừa chỗ cho thêm một bộ.

## Kết quả đo

Mọi số dưới đây đo trên laptop, 100 s mỗi file. Ne = 0 ở mọi file, tức không có bộ lỗi nào (đã kiểm tra trên máy).

| Tập | Số file | n_max | Sparrow cả tấm | HPFN không nhân đôi | HPFN nhân đôi |
|---|---|---|---|---|---|
| Mẫu (set_000000, 000040, …) | 25 | 541 | 433 | 449 | 453 |
| Kiểm chứng (25 file khác) | 25 | 522 | chưa chạy | 428 | 435 |
| Lab, bản đầu không nhân đôi | 50 | 1063 | 799 | 880 | chưa chạy |

So từng file trên tập kiểm chứng, nhân đôi thắng 7 file, hòa 18 file, thua 0 file; xác suất có được kết quả đó do may rủi là 1,6 % (kiểm định dấu). Chạy lại cùng một cấu hình chỉ lệch khoảng 2 bộ trên 25 file, nên mức hơn 7 bộ không phải nhiễu (đã kiểm tra trên máy).

### Những ý đã đo nhưng không giúp

| Ý | Kết quả đo | Lý do (tôi đoán) |
|---|---|---|
| Dịch khít cài răng cưa giữa các khối | Có và không có cùng ra 449 bộ, 25 file hòa | Mép khối gần thẳng, nên bước lặp chỉ dài hơn khối khoảng 1 mm |
| Nén tự do cả tấm sau khi lát | Không thêm bộ ở cả 25 file | 100 s không đủ cho sparrow nén vài trăm mảnh |
| Shrink (bóp khối cho vừa thêm 1 bộ) khi đã nhân đôi | Được nhận 0 lần | Nhân đôi đã lấy hết phần dư |
| AI chọn cấu hình cho từng file | Chọn cấu hình tốt nhất cho từng file chỉ hơn 2 bộ trên 25 file mẫu, 0 bộ trên 25 file kiểm chứng | Các cấu hình cho kết quả gần như nhau |

Khoảng cách còn lại: không file nào chạm n_max, mỗi file thiếu 2 đến 7 bộ. Phần thiếu đến từ mật độ: đạt n_max cần mật độ khoảng 0,978, còn HPFN đang ở khoảng 0,81 đến 0,86 (đã kiểm tra trên máy).

## Quyết định và bước tiếp

| Việc | Ai làm | Trạng thái |
|---|---|---|
| Chọn hướng mới cho phần AI: dự đoán lúc dừng sớm, hay giữ bộ chọn cấu hình và ghi thật lợi ích nhỏ | Line | OPEN |
| Sửa proposal: lấy nhân đôi chu kỳ làm điểm mới, thay mục tiêu bằng số đo ở bảng trên | Claude, sau khi Line chọn | OPEN |
| Chạy x9_dbl2 trên đủ 1000 file ở máy trường | Line | OPEN |
| Đưa web ra Internet và đo thời gian qua web thật | Line duyệt, Claude làm | BLOCKED |
| Commit CSV kết quả và ảnh trong tài liệu này | Line ra lệnh push | OPEN |

## Nguồn
- Dữ liệu `data/train/*.json`, 1000 file (2026-12-04 đến 2026-12-12, đã kiểm tra trên máy)
- `results/x*.csv`, `results/c_*.csv`, `results/experiments.md`, `results/experiments-confirm.md` (2026-12-13 đến 2026-12-14, đã kiểm tra trên máy)
- Kết quả lab 50 file `hpfn-lab/results/ab50.csv` (kho lab riêng, không nằm trong repo này) (2026-12-13, đã kiểm tra trên máy)
- Log `results/c_x9_dbl2.stderr.log` cho số liệu bước nhân đôi (2026-12-14, đã kiểm tra trên máy)
