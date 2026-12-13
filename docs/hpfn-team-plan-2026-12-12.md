# HPFN: kế hoạch xây dựng cho team

2026-12-13 · Line · CHỐT
> Mục đích: ghi các quyết định đã chốt, phạm vi vòng loại, kiến trúc code, gói việc và lịch để team code ngay. Ý tưởng và lý do nằm trong README.md (proposal).

## TL;DR

- Vòng loại build và nộp phần lõi: solver, validator, web tối giản, số đo thật trên tập mẫu 50 file, hồ sơ theo Mẫu S1. Industrial mode, xem xếp trực tiếp, bảng tiết kiệm và trợ lý LLM để dành, viết trong giờ chung kết (mục 3).
- Lịch 2026-12-13 đến 2026-12-20: WP1 và E1 trước, rồi engine, lát trộn, điều phối, web, AI, hồ sơ (mục 6). Claude điều phối, Codex viết code, team kiểm và chạy thí nghiệm.
- Không CI, hạ tầng 0 đồng: chạy `check` cục bộ, commit khoảng 2 giờ một lần. Đa luồng theo một quy tắc: tổng luồng không vượt số nhân vật lý.

## 1. Vòng loại được chấm thế nào

| Nguồn | Nội dung |
|---|---|
| Thể lệ, lịch trình | Giám khảo "chấm ý tưởng sơ bộ", chọn tối đa 10 đội vào chung kết |
| Thể lệ, hồ sơ đăng ký | Gồm tên đội, trưởng nhóm và proposal |
| Đề thi | "Dựa theo chất lượng sản phẩm Vòng loại, Ban Giám khảo sẽ chọn" |
| Trả lời của BTC | Chọn theo chất lượng sản phẩm vòng loại; chung kết kế thừa sản phẩm đó |
| Đề thi, phần chấm | Bộ test chỉ dùng để chấm sau khi vào chung kết |
| Thể lệ, Điều 15 | Sáng tạo 20, kỹ thuật và AI 25, khả thi 20, sản phẩm và demo 15, thuyết trình 10, AI có trách nhiệm 10 |

Vòng loại không chấm bằng WA trên bộ test ẩn. Team coi Điều 15 là thang chấm, nặng nhất là sáng tạo, kỹ thuật và AI, khả thi, sản phẩm và demo (tôi đoán). Vì vậy bài nộp vòng loại gồm proposal có số đo thật, link web chạy được và ảnh bố cục thật.

## 2. Quyết định đã chốt

| Chủ đề | Chốt | Lý do |
|---|---|---|
| Engine | sparrow 0.3.0 và jagua-rs 2.0.0, ghim `rev` | Tách chồng lấn tốt nhất có sẵn; Line xác nhận thư viện với BTC |
| Khe | Chỉ `min_item_separation` = 1,01 mm trên instance; không tự phình mảnh | Phình hai lần thành khe 2 mm |
| Mép vải | Nới container để bù phần jagua-rs co, trừ 0,005 mm | Mảnh chạm được mép mà không thò ra do f32 |
| Hình tròn | Engine dùng đa giác ngoại tiếp, sai số dưới 0,01 mm; validator dùng hình tròn thật | Đề có hình tròn, train không có |
| Ô | Họ ô k = 1 đến 4; giữ ô dài ít nhất 1,5 lần đường kính mảnh lớn nhất | Ô ngắn bị suy biến ở nhiều file |
| Dịch khít | Quét bước 2 mm rồi tìm nhị phân trong từng khoảng khả thi; đo khoảng cách f64 | Tính khả thi không đơn điệu với hình lõm |
| Lát | Quy hoạch động trên bước lặp của mọi cặp ô, gồm ô xoay 180° | Lát một loại ô mất tới 7,8 % số bộ |
| Đuôi | Giải như dải tựa mép x = 6000, rồi dịch khít sang trái | sparrow chỉ giải dải chữ nhật |
| Nén tự do | Chỉ khi file dưới 300 mảnh; có cấu hình "cả tấm" cho nhóm này | Nén 15 s trên 500 mảnh gần như vô ích |
| Validator | Sửa theo bộ: loại bộ vi phạm, đánh số lại, kiểm lại | Luật chỉ trừ bộ lỗi, không trừ cả nghiệm |
| AI | LightGBM, nhãn bước lặp mỗi bộ, 200 đến 300 file, tối đa 36 cấu hình | Nhãn liên tục ít nhiễu hơn số bộ nguyên |
| Web | axum; `POST /jobs` trả id ngay; SSE kèm polling; nhiều file chạy đồng thời, chia nhân | Không request nào chặn 100 s |
| Hosting | 0 đồng: laptop 7840H cắm điện, Tailscale Funnel cho URL `ts.net` cố định; Cloudflare Quick Tunnel dự phòng; trang tĩnh GitHub Pages; laptop thứ hai cùng bản build | Named tunnel cần mua tên miền; Space Docker của Hugging Face cần gói trả phí |
| LLM | Viết ở chung kết: Ollama với Qwen3-4B, chuyển lời nói thành tham số; tắt khi chạy có đo giờ | Không giúp số bộ vòng loại; viết ở chung kết thì được tính điểm |
| Đa luồng | Tổng luồng của mọi lần chạy sparrow không vượt số nhân vật lý; P2 chia rộng rồi loại dần; P3 chạy 2 × 3 luồng | sparrow tự chạy `n_workers` luồng mỗi lần; chạy quá số nhân thì mọi lần chạy chậm đi |
| CI | Không dùng; script `check` cục bộ khoảng 10 s | Hackathon cần tốc độ |

## 3. Điều 9: nộp gì, giữ gì cho chung kết

Luật áp dụng (đã kiểm tra trên máy, thể lệ bản 2026-12-12):

- Điều 9.1: mọi dòng mã chung kết viết trong 24+ giờ, ở repo mới tạo sau khi công bố đề, commit khoảng 2 giờ một lần. Sản phẩm chung kết bắt buộc kế thừa vòng loại.
- Điều 9.2: mã đội viết trước chỉ được dùng nếu công khai trước khai mạc (08:00 26/12/2026) và khai báo đủ; phần này không được điểm sáng tạo, kỹ thuật.
- Bảng xử lý vi phạm: khai báo sai mã có sẵn bị trừ tới 30 điểm hoặc truất quyền; dùng sản phẩm làm sẵn bị truất quyền.
- BTC câu 11: viết thử trước rồi viết lại ở chung kết là "thoải mái" (trả lời miệng, theo một nguồn, chưa kiểm).

Không có loại "mã cất ở local, chung kết mới tung ra". Mã viết trước mà chưa công khai thì không được đưa vào repo chung kết. Chép vào sẽ phạm cả 9.1 và 9.2, và lịch sử commit 2 giờ một lần sẽ lộ các lần thêm cả nghìn dòng (tôi đoán). Cách hợp lệ là chia làm ba nhóm:

| Nhóm | Gồm | Để ở đâu | Dùng ở chung kết thế nào |
|---|---|---|---|
| Nộp vòng loại | Mọi thứ làm tăng điểm vòng loại: solver P0 đến P5 kèm chia nhân, validator và bộ ca thử, web tối giản (gửi file, tiến độ, SVG, bảng validator, tải JSON), bộ chọn cấu hình bản đầu và mô hình, nhãn, harness đo, bảng số, ảnh bố cục | Repo riêng tư khi làm; chuyển công khai lúc nộp, trước 20/12/2026 23:59; gắn tag `vong-loai` | Repo mới dùng repo này làm git dependency ghim tag, khai báo là mã có sẵn. Hợp lệ, giữ sản phẩm chạy được, nhưng không xin điểm |
| Để dành, viết trong 24+ giờ | Industrial mode, xem xếp trực tiếp bằng Canvas, bảng tiết kiệm, trợ lý LLM, một hướng mở rộng, bộ chọn huấn luyện lại | Chỉ có thiết kế trong proposal; bản tập nếu có nằm ở repo riêng tư khác | Viết mới trong repo chung kết; đây là phần xin điểm sáng tạo và kỹ thuật |
| Giữ ở local, không phải mã | Thiết kế chi tiết cho phần chung kết bằng văn xuôi, bảng tham số tốt, kết quả thí nghiệm, danh sách lỗi đã gặp, kịch bản demo | Thư mục riêng của team, ngoài repo | Đọc để viết nhanh; thể lệ chỉ tính mã, thư viện, mô hình và mẫu là "có sẵn" |
| Bản tập ở local | Code thử các hướng mở rộng mục 9 của proposal: nhiều cỡ trong một sơ đồ, xuất DXF, vùng lỗi vải, nhiều tấm | Repo riêng tư khác, không nộp, không public | Không chép file. Trong 24+ giờ, team viết lại từ ghi chú thiết kế vào repo mới; đây là phần xin điểm |

Bộ chọn cấu hình cũng được làm lại trong giờ thi: pipeline sinh nhãn chạy lại trong khoảng 3 giờ máy, nên mô hình chung kết là mô hình mới. Team không giấu phần nào quyết định số bộ hay độ tin cậy, vì BGK chọn đội theo chất lượng sản phẩm vòng loại. Phần để dành là phần trình diễn và mở rộng: chúng ít giúp vòng loại, nhưng viết ở chung kết thì được tính điểm.

### Vòng loại nộp gì

| Thứ nộp | Nội dung | Nguồn |
|---|---|---|
| Hồ sơ Mẫu S1 (file Word) | A1 đến A5 thông tin đội; B1 tổng quan nghiên cứu; B2 ý tưởng, tính cấp thiết, tính mới; B3 kết quả sơ khởi có số đo; B4 tài liệu tham khảo; B5 mục tiêu và nội dung; B6 sản phẩm | Hai hồ sơ tham khảo cùng dùng mẫu này (theo một nguồn, chưa kiểm); Line xác nhận mẫu với BTC |
| File output | JSON cho các file BTC yêu cầu, qua validator | Trả lời của BTC |
| Link mã nguồn | Repo vòng loại, chuyển công khai đúng lúc nộp để giám khảo mở được | Trả lời của BTC; Điều 9.2 |
| Link web | URL Tailscale Funnel; trang tĩnh GitHub Pages kèm ảnh bố cục | Trả lời của BTC |

Mục B1 cần đội tự đọc các bài gốc rồi tự viết. Danh sách đọc: Burke và cộng sự 2006 (Bottom-Left-Fill), Egeblad và cộng sự 2007, Umetani và cộng sự 2009, Elkeran 2013, Bennell và Oliveira 2008, hai bài về sparrow và jagua-rs. Không chép câu chữ từ hồ sơ tham khảo. Mục B3 dùng bảng E1 trên tập mẫu 50 file và ảnh bố cục thật.

Repo vòng loại công khai nhưng không gắn giấy phép mã nguồn mở. README ghi rằng repo công khai để tuân thủ Điều 9.2 và bản quyền thuộc đội. Cách này giữ quyền đàm phán với nhà tài trợ theo Điều 19 và Điều 21; giấy phép MPL-2.0 của jagua-rs vẫn áp dụng cho phần của jagua-rs.

## 4. Kiến trúc code

Một crate Rust, chia module theo người làm để không ai sửa trùng file:

```text
hpfn/
  Cargo.toml
  src/
    lib.rs
    types.rs       kiểu dữ liệu chung (WP1)
    io.rs          đọc input, ghi output qua emit (WP1)
    geom.rs        khoảng cách đoạn, điểm trong đa giác, hình tròn (WP1)
    validate.rs    validator f64, sửa theo bộ (WP1)
    shelf.rs       nghiệm an toàn P1 (WP1)
    engine.rs      dựng instance sparrow, giải dải có hạn giờ (WP2)
    pitch.rs       dịch khít từng cặp ô (WP3)
    tiling.rs      quy hoạch động lát trộn, giải đuôi (WP3)
    select.rs      đặc trưng, bộ duyệt cây LightGBM (WP5)
    solve.rs       các pha, BestStore, luồng canh giờ (WP4)
    bin/hpfn.rs    CLI: hpfn solve in.json -o out.json --deadline 100
    bin/server.rs  web axum (WP6)
  web/             index.html, app.js (Canvas, SVG)
  tools/           Python: chạy lưới cấu hình, sinh nhãn, huấn luyện, E1; oracle Node
  check.ps1        build, chạy 3 file mẫu, validator
  THIRD_PARTY.md
```

Kiểu dữ liệu chung, khớp định dạng JSON của đề (`L`, `W`, `pieces` với `id`, `quantity`, `vertices` hoặc `radius`; output `placements` với `set_id`, `piece_id`, `vertices` hoặc `center`):

```rust
pub struct PieceType { pub id: String, pub qty: u32, pub verts: Vec<[f64; 2]>, pub radius: Option<f64> }
pub struct Instance { pub l: f64, pub w: f64, pub gap: f64, pub types: Vec<PieceType> }
pub struct Placement { pub type_idx: usize, pub set_id: u32, pub theta: f64, pub tx: f64, pub ty: f64 }
pub struct Solution { pub placements: Vec<Placement> } // n = số set_id khác nhau
pub struct Cell { pub k: u32, pub length: f64, pub placements: Vec<Placement> }
```

Quy ước: θ là góc quay quanh gốc tọa độ riêng của mảnh, rồi dời (tx, ty). Mọi tọa độ output chỉ sinh qua `emit` trong `io.rs`. Không module nào khác ghi tọa độ đỉnh.

## 5. Gói việc

| Gói | Người | Đầu ra | Xong khi | Phụ thuộc |
|---|---|---|---|---|
| WP1 Nền móng | A | `types`, `io`, `geom`, `validate`, `shelf`, CLI chạy P1 | 1000 file train ra output hợp lệ dưới 2 s; validator khớp oracle trên output thật và ca sát ngưỡng | Không |
| WP2 Engine | B | `engine.rs`: giải dải k bộ với hạn giờ, góc, `poly_simpl_tolerance` | Ô 2 bộ của 30 file qua validator sau khi `emit` | WP1 `types` |
| WP3 Tuần hoàn | C | `pitch.rs`, `tiling.rs` | Bố cục lát trộn và đuôi qua validator; E4 có số | WP2 |
| WP4 Điều phối | A sau WP1 | `solve.rs`: pha, chạy song song, BestStore, canh giờ, `catch_unwind` | Không file nào quá 100 s; engine panic vẫn ra output | WP1, WP2 |
| WP5 Đo và AI | D | Harness Python: E1, B1, lưới cấu hình, nhãn, LightGBM, xuất JSON; `select.rs` | Bảng E1 và B1 trên 30 file; E9 có khoảng tin cậy | sparrow CLI cho E1; WP2 cho lưới |
| WP6 Web | E | `server.rs`, `web/`: gửi file, tiến độ, SVG, bảng validator, tải JSON; tunnel | Gửi 3 file từ mạng khác, nhận output dưới 110 s | WP4 cho solver thật; dùng P1 trước |
| WP7 Hồ sơ | Line | Mẫu S1: B1 tự viết, B3 từ số đo, ảnh bố cục | Hồ sơ đủ mục, có số đo thật | E1, E4 |

Code do Codex viết theo từng gói, Claude viết đặc tả và kiểm đầu ra; người được giao gói đọc lại code và chạy thí nghiệm. WP1 luôn làm đầu tiên vì mọi gói khác cần validator.

```mermaid
flowchart LR
  W1[WP1 Nền móng] --> W2[WP2 Engine]
  W2 --> W3[WP3 Tuần hoàn]
  W1 --> W4[WP4 Điều phối]
  W2 --> W4
  W3 --> W4
  W5[WP5 Đo và AI] --> W4
  W4 --> W6[WP6 Web]
```

## 6. Lịch 2026-12-13 đến 2026-12-20

| Ngày | Việc | Kết quả cần có |
|---|---|---|
| 13/12 | WP1; phòng thí nghiệm E1 chạy sparrow CLI trên ô 1, 2, 4 bộ | Validator và nghiệm kệ trên 1000 file; mật độ ô đầu tiên |
| 14/12 | WP2 engine; B1 trên tập mẫu 50 file; E7 oracle | Ô k bộ qua validator; số B1 |
| 15/12 | WP3 dịch khít, lát trộn, giải đuôi | Bố cục đầy tấm qua validator; E4 bản đầu |
| 16/12 | WP4 điều phối, chia nhân, canh giờ | Tập mẫu 50 file chạy đầu cuối dưới 100 s; E10 |
| 17/12 | WP6 web và tunnel; E6 stress | Gửi file từ mạng khác; E8 |
| 18/12 | WP5: lưới cấu hình chạy qua đêm, E3, nhãn, LightGBM | Bảng luật hoặc mô hình; E9 |
| 19/12 | Chạy số đo cuối, ảnh bố cục, WP7 hồ sơ Mẫu S1 | Bảng B3 và hình |
| 20/12 | Dự phòng; nộp trước 23:59 | Hồ sơ, output, link repo, link web |

Nếu trễ, cắt theo mục 8, không lùi ngày nộp.

## 7. Cổng đi tiếp

Mỗi cổng là điều kiện đo được. Chưa qua cổng thì không làm phần sau nó.

1. G1: validator khớp oracle Node trên mọi ca thử; P1 cho 1000 file hợp lệ.
2. G2: E1 có số. Nếu ô cộng lát thua B1 ở mọi nhóm file, team chuyển trọng tâm sang cấu hình "cả tấm" và giữ lát trộn làm nghiệm khởi đầu.
3. G3: pipeline đầu cuối qua web giữ hạn 110 s trên 10 file liên tiếp.
4. G4: E9 cho AI thắng cấu hình mặc định. Không thắng thì dùng bảng luật từ E3 và ghi rõ trong proposal.
5. G5: proposal thay mục tiêu bằng số đo, kèm ảnh bố cục thật, rồi nộp vòng loại.

## 8. Thứ tự cắt khi thiếu giờ

Cắt từ trên xuống. Không bao giờ cắt validator, nghiệm an toàn, luồng canh giờ, và ô cộng lát cộng giải đuôi.

1. Nén tự do P4.
2. Loại dần cấu hình giữa pha; giữ chia nhân cố định.
3. Ghép cặp 0°/180° trong nghiệm kệ.
4. LightGBM, thay bằng bảng luật từ E3.
5. Trang tĩnh GitHub Pages.

## 9. Câu hỏi Line gửi BTC

Team không chờ trả lời; câu trả lời chỉ chỉnh chi tiết.

1. Vòng loại nộp gì: chỉ proposal, hay thêm link web, repo, video? Chấm theo thang Điều 15 hay thang khác?
2. Mã và mô hình viết cho vòng loại có tính là "mã có sẵn" theo Điều 9.2 ở chung kết không, khi chung kết bắt buộc kế thừa vòng loại?
3. Khi chấm, BTC gửi các file tuần tự hay đồng thời lên web của đội?
4. Dùng sparrow (MIT) và jagua-rs (MPL-2.0) có hợp lệ không, nếu đội khai báo đầy đủ?
5. Đội viết thử một tính năng trong repo riêng tư, không công khai, rồi ở chung kết viết lại từ đầu trong repo mới, không chép file. Cách này có hợp lệ theo Điều 9.1 không? (BTC đã trả lời miệng "thoải mái"; câu này để có văn bản.)
6. Hồ sơ vòng loại có phải theo Mẫu S1 không, và nộp qua kênh nào?

## 10. Quy ước làm việc

- Mỗi người chỉ sửa module của gói mình; đổi `types.rs` phải báo cả team.
- Chạy `check.ps1` trước mỗi commit; commit khoảng 2 giờ một lần, message ghi gói việc.
- Dataset train để ngoài repo, không đăng lại dữ liệu của BTC.
- Ghi lại công cụ AI đã dùng, phạm vi và mục đích, để điền bản khai theo mẫu BTC.
- Số đo ghi vào `results/` dạng CSV, kèm commit hash và máy chạy.

## Nguồn

- Đề thi vòng loại, định dạng JSON và quy định dữ liệu; thể lệ, lịch trình, Điều 2, Điều 9, Điều 15 (2026-12-12, đã kiểm tra trên máy).
- Trả lời của BTC cho câu hỏi của đội (2026-12-12, theo một nguồn, chưa kiểm).
- Đánh giá khả thi độc lập của reviewer Fable 5.2: ước lượng làm được, thứ tự cắt, phát hiện về khe, phần dư, nhãn AI và tunnel (2026-12-12, theo một nguồn, chưa kiểm).
- github.com/JeroenGar/sparrow, `README.md`: `min_item_separation` trên instance, chế độ góc (2026-12-12, read).
- Tài liệu Tailscale Funnel, Cloudflare Tunnel và Hugging Face Spaces cho phần hosting 0 đồng (2026-12-12, read qua context7); chi tiết ở mục Nguồn của proposal.
