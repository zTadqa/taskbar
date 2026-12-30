# Giữ Smooth nhẹ qua từng lần cập nhật

Dành cho người sửa mã hoặc AI tiếp quản. Chạy ở thư mục chứa Cargo.toml, trên Windows 11 x64 bằng PowerShell 7. Giữ một bản release tốt đã thử trên máy thật. Mỗi bản mới phải so lại với mốc đó để phát hiện chậm dần qua nhiều lần sửa.

## Bắt đầu trong một phút

1. Đọc [DESIGN.md](DESIGN.md) và xem `git status --short`. Giữ thay đổi dở của người khác. Lưu bản tốt **trước khi** cài đè, ngoài cây mã nguồn. Chỉ chạy tệp tin cậy.
2. Chạy các lệnh dưới đây. Lệnh cuối dùng bản đang cài làm mốc nếu bỏ `-Before`, dùng `target\release\smooth.exe` nếu bỏ `-After`. Thay đường dẫn mẫu bằng mốc lưu riêng. Nếu đã có cả hai EXE thì chạy hai dòng cuối.
3. Đọc bảng và `out/perf-*/comparison.csv`. Bất kỳ lỗi nào cũng dừng phát hành để tìm nguyên nhân. Lệnh đo không cài, không đăng, không nhận phím tắt của người dùng.

```powershell
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release -p smooth-shell
pwsh -NoProfile -File tools/perf.ps1 -SelfTest
pwsh -NoProfile -File tools/perf.ps1 -Before D:\SmoothLab\stable.exe -After target\release\smooth.exe
```

Khi đã có đủ thư viện, thêm `--offline` vào lệnh Cargo build, test và clippy. So cùng chế độ build. Dùng `-Pairs 1` để dò nhanh, mặc định 3 cặp để quyết định, 5 khi kết quả dao động. Giữ nguyên nguồn điện, chế độ nguồn, số cửa sổ, màn hình và tỉ lệ hiển thị. Đóng tác vụ nặng của chính mình trước khi đo. Không đóng cửa sổ của người dùng.

## Đọc kết quả

[tools/perf.ps1](../tools/perf.ps1) gọi `--render bench` trong cửa sổ ẩn, đổi thứ tự cũ/mới sau mỗi cặp. Mỗi lượt có thư mục dữ liệu thử riêng. Nó lưu phiên bản và SHA-256, đầu ra từng lượt, lỗi và CSV. Nếu trùng tệp, đổi tệp giữa chừng, thiếu hàng cần đo, số lượt thao tác khác nhau hoặc một tiến trình vượt 240 giây, phép so không hợp lệ. Không đưa thư mục `out/` lên Git.

Mỗi ô so sánh là **trung vị của các lượt**. Giới hạn bằng mốc cộng phần dung sai lớn hơn trong hai cột cuối. Đây là ngưỡng điều tra ban đầu, không phải cam kết cho mọi máy.

| Cột | Ý nghĩa | Tương đối | Tối thiểu |
| --- | --- | ---: | ---: |
| Median | Thời gian luồng giao diện từ lần thứ hai | 30% | 2 ms |
| First | Lần đầu mỗi thao tác trong bài đo | 50% | 6 ms |
| Worst | Lần chậm nhất trong các lần sau | 50% | 6 ms |
| Later | Đợt xử lý lâu nhất khi chuyển động tiếp diễn | 50% | 6 ms |
| Paints | Tổng số lần vẽ lại trong cùng kịch bản | 20% | 4 lần |
| MiB | Bộ nhớ riêng còn trong RAM sau trim của bài đo | 15% | 8 MiB |

Riêng rê chuột qua ứng dụng, rê vào nút, nhấn nhả và biểu tượng nhảy phải giữ trung vị **0 lần vẽ lại**. Xem cả các đỉnh ở từng tệp thô. Một lần khựng lớn vẫn đáng điều tra dù trung vị đạt. Máy thật có thể khác vì lệnh ẩn không đo độ trễ từ phím đến điểm ảnh hay nhịp của compositor. MiB ở đây không phải RAM lúc nghỉ.

### Đo RAM đỉnh

Mỗi lần chạy `tools/perf.ps1` lưu thêm `peak.csv`. Cột `PeakWorkingSetMiB` là mức RAM vật lý cao nhất Windows ghi nhận cho tiến trình chạy bài đo, gồm cả trang dùng chung. Công cụ đọc lại mỗi 150 ms đến khi tiến trình thoát, nên có thể thiếu đỉnh ngay trước khi thoát. Ô trống là thiếu dữ liệu. Cột này bổ sung cho 96 chỉ số và không đổi ngưỡng chặn.

Phân biệt ba số khi so hai bản

| Chỉ số | Cách đọc |
| --- | --- |
| Đỉnh RAM thường trú của tiến trình (PeakWorkingSet64) | Mức cao nhất từ khi tiến trình khởi chạy, gồm các trang riêng và các trang có thể dùng chung, chẳng hạn mã thư viện. Mở lại Win+Tab trong cùng tiến trình không đặt lại đỉnh. |
| RAM thường trú riêng (Working Set Private) | Các trang riêng đang nằm trong RAM ở thời điểm lấy mẫu. Lấy giá trị lớn nhất trong chuỗi mẫu có thể bỏ sót đỉnh giữa hai mẫu. |
| Bộ nhớ riêng đã cam kết (PrivateMemorySize64) | Dung lượng Windows đã cam kết cho tiến trình, kể cả phần hiện không nằm trong RAM. |

Để tính phần có thể dùng chung, trừ RAM thường trú riêng khỏi tổng thường trú **của cùng một mẫu**. Đừng lấy hai số đỉnh trừ nhau. Ghi rõ có áp trần thường trú hay không. Trần thấp có thể làm giảm số đo trong lúc lượng bộ nhớ ứng dụng yêu cầu vẫn giữ nguyên.

- So trung vị từng bản và xem lượt cao nhất. Cùng độ phân giải, DPI, số cửa sổ và kịch bản. Ghi riêng tiến trình phụ. Đừng cộng các đỉnh ở hai thời điểm khác nhau.
- Để khoanh vùng, tách lượt Start và Quick Settings khỏi lượt Win+Tab với nhiều desktop. Thu RAM riêng định kỳ trong lúc mở, ghi tiếp sau khi đóng. Bài đo ẩn dùng ảnh nền tổng hợp nên mức đỉnh không đại diện cho cả ngày làm việc.
- Trong `shell/src/helper.rs`, ghi ba cỡ ảnh qua cùng bộ mã hóa trực tiếp vào tệp tạm rồi đổi tên. Nếu sửa, so từng byte với `pack` và đo riêng RAM đỉnh của tiến trình ghi ảnh. Kiểm tra cả tệp lỗi và việc đọc lại bằng `Art::open`.
- Khi sửa các nút trên bảng, thử rê chuột, nhấn, cuộn, đổi DPI, mất thiết bị và mở lại sau khi thu hồi tài nguyên. Kiểm tra số lần vẽ lại.

## Khi bị chặn

- Xem cột Failed và tệp cùng tên lượt đo. Nếu khác điều kiện, ghi lại nguyên nhân rồi chạy lại cả hai bên. Không chọn riêng lượt đẹp.
- Nếu Median hoặc Paints tăng, xem thêm `painting`, `ours`, `pump50`, `sumDraw` trong tệp thô. So với thay đổi mã gần nhất. Sửa từng nguyên nhân và chạy lại. Nếu thiếu hàng do đổi tên bài đo, cập nhật cả bộ đọc và bài tự kiểm tra, giữ kịch bản tương đương.
- Nếu cần thay mốc do thay đổi chức năng có chủ ý, giữ mốc cũ, ghi lý do, kết quả so sánh và người duyệt. Không tự nới ngưỡng hoặc tự lấy bản vừa dựng làm mốc. Mốc dài hạn và bản vừa phát hành có thể khác nhau. So thêm với bản vừa phát hành khi chuẩn bị cập nhật.

## Tìm đúng chỗ cần sửa

| Dấu hiệu | Đọc trước | Điều phải giữ |
| --- | --- | --- |
| Gõ Start chậm | `core/src/search.rs`, `shell/src/search.rs` | Dùng lại vùng nhớ trong một truy vấn. Đừng tìm lại app đã có. Thử `reso`, `vsc`, `micrồt`, từ có và không dấu, ghim và gỡ ghim. |
| Alt+Tab hoặc Win+Tab chậm khi nhiều cửa sổ | `shell/src/desktops.rs`, `input.rs`, `views/switcher.rs`, `compose/src/thumbs/stack.rs` | Đối chiếu handle trước khi dùng vị trí. Hủy chỉ mục sau mỗi lượt. Thử đổi thứ tự, lọc, đóng, Esc, đổi desktop rồi quay lại. |
| Tốn CPU khi đứng yên | `shell/src/app.rs` trong `look_around`, `Tick`, `jobs.rs` | Dùng sự kiện, chỉ thăm dò khi cần. Giữ kiểm tra dự phòng cửa sổ sau 2 giây. Không hỏi trạng thái game nhiều lần trong cùng lượt. |
| RAM tăng sau đóng bảng | `compose/src/gfx.rs`, `shell/src/helper.rs`, `icons.rs` | Kiểm tra helper đã thoát, tài nguyên vẽ và hình nền được trả. Thử mở lại sau khi nghỉ và sau sleep. Không ép trim liên tục để làm đẹp số. |
| Cập nhật chậm | `shell/src/update.rs`, `app.rs`, `guard.rs`, `platform/src/web.rs`, `core/src/release.rs` | Gộp kiểm tra trùng, bỏ câu trả lời cũ. Giữ giới hạn dung lượng, SHA-256, tên `smooth.exe`, chuỗi `Smooth x.y.z`, giám sát 20 giây và quay lui. |

Đường dẫn trong bảng tính từ `crates/`. Giữ nguyên kính, độ nét, nhịp chuyển động, phím tắt và khả năng khôi phục thanh Windows. Không thêm luồng nền chỉ để đo.

## Nhịp chuyển desktop trong Win+Tab

- Chỉnh thời gian trong `crates/motion/src/lift.rs`. Chạy `cargo test --locked -p smooth-motion lift::`, `cargo test --locked -p smooth-compose thumbs::stack` và `cargo test --locked -p smooth-shell folding_sheets`. Chạy thêm bộ kiểm tra cập nhật bên dưới.
- Thử bấm nền desktop hiện tại, chuyển sang desktop bên cạnh, nhảy xa, bấm ngược khi ảnh đang hiện, chọn cửa sổ vừa thu nhỏ rồi mở lại ngay. Thử cả Ctrl + phím mũi tên, Page Up/Down, Esc và giảm chuyển động. Đối chiếu ảnh, tiêu đề, điểm bấm và thời điểm trả bàn phím. Thử cả lúc Explorer từ chối đổi desktop.
- Mốc ở tốc độ thường là 240 ms khi mở hoặc trở về và 280 ms khi lật. Với đường đi từ trạng thái đứng yên, bước đầu ở 60 Hz dưới 2,5% quãng đường và bước lớn nhất dưới 11%. Khi đảo chiều, giữ vị trí, tốc độ và độ mờ kể cả lúc đổi từ ảnh nhỏ sang ảnh đủ cỡ. Giữ cùng đường cong cho hình và phần cắt. Thử ở 60, 120 và 144 Hz.
- Các mốc trên kiểm tra phép tính. Đo nhịp hiển thị thật trên màn hình riêng, ghi p95, khung chậm nhất và số khung trễ. Khi so RAM và thời gian xử lý, cố định số cửa sổ và desktop giữa hai bản.

### Kiểm tra khi mở lại và khi đổi desktop thật

- Giữ nguyên số cửa sổ và desktop khi so hai bản. Đo riêng lần đầu, lần mở lại và sau nghỉ. Khi mở lại cùng desktop không lọc, kiểm tra số lượt vẽ. Khi đổi tên cửa sổ, biểu tượng, số cửa sổ, màn hình, bộ lọc, tiêu đề hoặc ảnh nền, nội dung phải được vẽ lại. Kiểm tra thông tin của cửa sổ đang chọn và con trỏ tìm kiếm.
- Kiểm tra lúc bấm Win mà không bấm Tab, Win rồi nhả, Win+E, Win+Tab rất nhanh và giữ Win trước khi bấm Tab. Khi đã dùng Win+Tab, lần giữ Win tiếp theo có thể chuẩn bị sẵn nội dung từ lần quét gần nhất. Xem cả hàng `and Win+Tab is prepared` lẫn `after a rest: Win+Tab` trong log. Không báo phần chuẩn bị như thời gian tiết kiệm. Nếu cửa sổ đổi giữa hai phím, lấy danh sách mới và vẽ lại.
- Nhãn desktop có khoảng trống giữa tên và các biểu tượng. Không cấp bề mặt vẽ cho đoạn trống này. Khi tìm kiếm có lớp phủ toàn trang thì phải vẽ đủ chiều cao. Kiểm tra 0, 1, 6 và hơn 6 cửa sổ, DPI 100%, 125%, 150%, 175% và 200%, rê vào biểu tượng cuối và bấm đúng chỗ.
- Cho nền cũ mờ trong 96 ms, lật đủ 280 ms. Đảo chiều giữa chừng rồi quay lại trang có ảnh. Kiểm tra hình cửa sổ và tiêu đề cùng xuất hiện, không nảy thêm và không thấy khung trắng.
- Trên máy thử, chờ rảnh, lưu desktop ban đầu, xác minh Smooth có tiêu điểm và sở hữu điểm bấm. Bấm trang kề, bấm phần nền trống để chuyển thật, xác nhận ID Windows đã đổi rồi quay lại. Dừng nếu người dùng tiếp quản. Không lưu nội dung màn hình.
- Đo riêng nhịp DWM, thời điểm DXGI LastPresentTime và AccumulatedFrames. Trả khung ngay nếu chỉ đo thời điểm. Muốn đọc điểm ảnh, đo thêm thời gian Map và thời gian giữ khung. Tránh tính khoảng sau khi hiệu ứng đã dừng vào p95. Giữ cả lượt xấu. Nếu công cụ nhận nhiều lần cập nhật gộp, khoảng giữa hai mẫu chưa đủ chứng minh ứng dụng bị đứng.
- Với các desktop dùng chung một ảnh, mở tệp một lần trong mỗi lượt vẽ. Sau khi các mặt đã sao chép phần ảnh cần dùng, bỏ ánh xạ tệp ở cả bước chuẩn bị khi giữ Win và bước vẽ sau khi bấm Tab. Giữ kết quả đọc lỗi cho tới khi có ảnh mới hoặc dọn bộ nhớ. Thử lật ngược và chuyển nhanh qua ba desktop. Bài đo ẩn dùng ảnh có sẵn trong bộ nhớ nên không thể hiện phần này.
- Xem riêng đỉnh bộ nhớ khi vẽ desktop thật và đỉnh tiến trình phụ ghi ảnh nền. Đối chiếu riêng bài đo ẩn vì nó nạp sẵn bảy bộ ảnh vào RAM. Không hạ độ phân giải hay đổi tải thử để làm đẹp số đo.

## Đỉnh RAM của Win+Tab

- Đo tiến trình giao diện từ khi mở mới. Ghi mã bản cài, độ phân giải, DPI, số màn hình, số cửa sổ, hình nền và thời gian chờ. Sau khi chờ cùng thời lượng, bấm qua desktop bên cạnh rồi quay lại, lật xem 16 lần và lặp vòng chuột. Xác nhận ID desktop sau từng lần bấm chuyển. Ghi `PeakWorkingSet64` cuối chuỗi, cả khi lần đầu đã thấp. Tách `PrivateMemorySize64`, RAM riêng thường trú, GPU và tiến trình phụ. Không cộng các đỉnh khác thời điểm.
- Đo ba bản để tránh nhầm giới hạn thường trú với giảm cấp phát. Nếu bản gốc có trần, dùng nó làm mốc tốc độ, giữ nguyên mã cũ và chỉ bỏ trần để đối chứng RAM, rồi đo bản tối ưu đã bỏ trần. Giữ nguyên ảnh, số lượt, thứ tự xen kẽ và ngưỡng. Không gọi dọn working set. Ghi cả đỉnh tiến trình, đỉnh cấp phát riêng lấy mẫu, thời gian CPU và lỗi trang. Bài chuẩn nạp sẵn bảy bộ ảnh nên cần đo thêm bảy desktop dùng chung ảnh từ đĩa trước khi kết luận.
- Tệp ảnh nền phiên bản SMA2 có ba ảnh. Lưu ảnh sắc nét thành dải dọc rộng 96 pixel để chỉ đọc các cột cần vẽ. Dùng XPRESS khi giảm được ít nhất một nửa. Ảnh cũ vẫn đọc được. Khi thay định dạng, đổi khóa bộ nhớ đệm, kiểm tra tệp thiếu dữ liệu, mép hai dải, dải cuối, ảnh nén và ảnh thô bằng `cargo test -p smooth-shell --test helper desktop_`. Chỉ ghi tệp hoàn chỉnh từ tiến trình phụ.
- Khi sửa `surface.rs` và `views/switcher.rs`, giữ kích thước lô-gic của trang. Chỉ bỏ các hàng pixel trong suốt giữa tiêu đề với ô đầu và phía dưới ô cuối. Kiểm tra vùng bấm của ảnh thu nhỏ, nền, ô tìm kiếm, nút đóng và desktop trống ở 100–200%. Đừng hạ độ phân giải hoặc thu nhỏ vùng vẽ nháp của Start.
- Khi hai desktop dùng chung tệp nền và cùng sân khấu, chỉ vẽ lại nền mờ khi nội dung thật sự thay đổi. Nhãn desktop trống có thể dùng lại nếu tên, số trang ẩn, ngôn ngữ, màu, kích thước và tỉ lệ không đổi. Thử đổi tên, đổi ảnh, có thêm cửa sổ, tìm kiếm không ra kết quả rồi xóa từ khóa. Kiểm thử folding_sheets_keep_only_the_shown_windows_and_reverse_without_a_window phải kiểm tra vùng bấm ở giữa desktop trống và số lượt vẽ khi lật về, kể cả sau đổi tên.
- Mỗi lần thử nhiều cây mã, dùng thư mục build riêng hoặc xác nhận từng gói đã biên dịch lại. So mã băm trước khi chạy. Nếu trùng, bỏ lô đo đó và sửa cách build. Phân biệt bản mô phỏng có gắn đầu đo với tệp release đem so trong tools/perf.ps1. Giữ cả log các lượt chậm và số mẫu ở từng chế độ.
- Giữ ngưỡng mở sau nghỉ, mở lại, chọn cửa sổ và cột Worst. Đo riêng thời gian chuẩn bị khi giữ Win. Thử cả lật nhanh và đảo chiều, ghi nhịp DWM cùng số mẫu DXGI bị gộp. Thời gian trên luồng giao diện chưa đủ kết luận về khựng trên màn hình. Dừng đo chuột nếu có người dùng máy.

## Hai bài thử trên Windows

Chạy từng lệnh trong phiên Windows có giao diện. Mỗi lệnh tạo một tiến trình thử riêng vì hai bài đăng ký cùng lớp cửa sổ. Khi chạy chung trong một tiến trình, bài đăng ký sau có thể báo `Class already exists`.

```powershell
cargo test --locked -p smooth-shell --bin smooth volume_does_not_take_the_edge_arrow -- --ignored
cargo test --locked -p smooth-shell --bin smooth reopen_during_landing -- --ignored
```

Thử thêm bằng chuột khi bảng âm lượng Windows đang hiện. Rê đến mép dưới, bấm mũi tên và kiểm tra thanh mở ngay. Thử lại ở mép trên và ở tỉ lệ hiển thị khác.

## Đóng Win+Tab và thu hồi RAM

- Đóng rồi mở lại sau khoảng 240–260 ms. Khi tác vụ nền đang đợi DWM sau khi ẩn lớp nền, lần mở mới phải dùng lại lớp nền và thay nhóm ảnh trực tiếp, tránh đợi thêm một khung trên luồng giao diện. Đọc cả cột Worst, không chỉ cột Median của Win+Tab. Giữ lại các lượt vượt ngưỡng khi tăng số cặp.

- Xem riêng `close the switcher` cột `Later` trong mỗi lượt. Bài này gộp Alt+Tab và Win+Tab. Để kiểm tra trên màn hình, mở Win+Tab, nhấn Esc, mở lại khi đang thu nhỏ và ngay khi hiệu ứng vừa xong. Lặp với chọn cửa sổ, đổi desktop, giảm chuyển động và màn hình phụ. Kiểm tra chớp nền, ảnh còn treo và độ trễ lần mở tiếp.
- Trong `shell/src/overlay.rs`, khi kết thúc bình thường, ẩn lớp che trước, giữ hình cửa sổ đến lúc Windows vẽ xong rồi thu dọn trên luồng giao diện. Chỉ hẹn kiểm tra trong lúc chờ, tối đa 250 ms. Nếu bị ngắt giữa chừng hoặc không tạo được luồng, đường dự phòng vẫn có thể chờ đồng bộ.
- Tách bài RAM khỏi bài nhịp khung hình. Trên máy thử, mở rồi đóng Start 4 lần, sau đó mở và đóng Quick Settings. Đo RAM riêng của tiến trình chính tại giây 1, 5, 9, 19, 22, 35 và 90. Ghi riêng phần chung và tiến trình phụ. Đo ít nhất 3 lần, đổi thứ tự và báo trung vị. Không ép hệ điều hành dọn RAM.
- Trong `crates/shell/src/app.rs`, `Tick::Trim` được hẹn sau 20 giây. Thử mở lại ở giây 19 và 22 trong hai lượt độc lập. Khi để menu mở, kéo thả hoặc chuyển cửa sổ qua mốc này, kiểm tra nội dung còn nguyên. Nếu đổi thời gian giữ bộ nhớ, đo lại cả tốc độ mở và RAM.

## Trước và sau khi cập nhật

- [ ] Trước khi cài, giữ bản tốt và bản sao dữ liệu riêng. Kiểm tra việc bàn giao giữa hai phiên bản khi tiến trình cũ thoát bình thường, thoát lỗi hoặc treo. Muốn kiểm tra đường tải thật, chạy lệnh dưới đây khi có mạng. Bài này tải và xác minh bản công khai, không cài.
- [ ] Dựng cặp ảnh bằng `--render` cho bar, start, search, switcher, wintab-4, quick, update và updating. So tối, sáng, tiếng Ba Lan và DPI đang dùng. Xem trực tiếp mọi cặp khác nhau.
- [ ] Trên máy thử độc lập, kiểm tra thủ công khi mạng chậm, mất mạng, tải dở, bấm xem bản mới lúc vừa mở, khởi động thất bại và treo. Xác nhận chỉ một lần hỏi khi hai yêu cầu chồng nhau. Không thử gây lỗi trên máy đang làm việc.
- [ ] Sau cài, so phiên bản và SHA-256 với bản đã duyệt. Kiểm tra cấu hình, đồng hồ đếm ngược, ghim, phím tắt, tự khởi động, taskbar Windows. Sau 40 giây kiểm tra tệp cũ đã dọn nếu không còn cập nhật. Thử đăng nhập lại, sleep, đổi DPI, màn phụ, game toàn màn hình và Esc.
- [ ] Đo CPU tích lũy trong 120 giây khi rảnh. Mở Start 4 lần, Win+Tab 3 lần, Quick Settings 1 lần. Ghi RAM ngay sau đóng và sau 90 giây, gồm working set riêng, phần dùng chung và tiến trình phụ riêng. Lặp lại để tìm xu hướng. Ghi cả số luồng và handle. Đo nhịp khung hình thật riêng, ghi p95 và khung chậm nhất. Không suy từ phép đo ẩn.
- [ ] Nếu bản đang phát hành có lỗi, dừng phát hành tiếp. Trên máy thử, dùng bản sao tốt và dữ liệu đã sao lưu. Với kênh công khai, làm theo quy trình phát hành phiên bản sửa có số cao hơn. Không tự hạ phiên bản của người dùng.

```powershell
cargo test --locked -p smooth-shell --bin smooth the_newest_release_can_be_found_and_fetched -- --ignored --nocapture
```

### Xác minh bản đã cài

Chạy sau khi **đã được phép cài**. Đưa vào bản EXE đã duyệt được giữ riêng. Với cài đặt mặc định, lệnh dưới đây so mã tệp, đọc phiên bản, xác nhận một tiến trình chính và tiến trình bảo vệ thanh Windows, chờ 45 giây rồi kiểm tra lại. Nếu cài ở nơi khác, thêm `-Installed` cùng đường dẫn đầy đủ đến `smooth.exe`.

```powershell
pwsh -NoProfile -File tools/verify-update.ps1 -Expected target\release\smooth.exe
```

Xem `out/post-update-*.json`. Nếu tiến trình khởi động lại hoặc mã không khớp, dừng quy trình và kiểm tra khả năng quay lui. `OldFile` hoặc `NewFile` còn thì kiểm tra có đang tải bản khác hay còn tệp bị giữ. CPU là số ms đã dùng trong khoảng quan sát. WorkingSetMiB gồm cả phần dùng chung của tiến trình chính. Không so trực tiếp với cột MiB của bài đo ẩn. Bước này không thay cấu hình, tự cài lại, kiểm tra cửa sổ có phản hồi hay đo độ mượt.

Hai công cụ trong `tools/` chỉ chạy khi được gọi. Với quy trình build riêng, gọi `perf.ps1` trước khi thay tệp, dừng khi mã thoát khác 0, rồi gọi `verify-update.ps1` sau khi mở bản mới. Không nhúng bài đo này vào chương trình của người dùng.

## Kiểm tra lúc đăng nhập

- Tách thời gian chờ Windows gọi Smooth khỏi thời gian Smooth dựng thanh. Ghi giờ tạo Explorer và tiến trình Smooth chính trong cùng phiên, sau đó ghi giờ thanh hiện. Đừng tính tiến trình `--watch` hoặc `--helper`. Dấu thời gian của `%LOCALAPPDATA%\Smooth\taskbar.txt` cho biết lúc bắt đầu thay thanh Windows nếu tệp được tạo mới trong phiên đó. Quan sát màn hình để xác nhận thời điểm thực sự nhìn thấy thanh.
- Bản cài có bật **Start with Windows** dùng tác vụ `Smooth Logon <SID>` của riêng người dùng để gọi bản cài với `--logon`. Kiểm tra đúng tài khoản, quyền thường, không đặt thời gian trễ, chạy được bằng pin. Đặt mức ưu tiên 4 cho ứng dụng tương tác. Với tác vụ cũ, kiểm tra lại mức ưu tiên trong Task Scheduler. Nếu đã có thanh thì lệnh đăng nhập không mở thêm Cài đặt.
- Vẽ các nút ghim trước khi quét cửa sổ và khởi động các dịch vụ nền còn lại. Kiểm tra trên desktop thử chưa có khay Explorer. Cửa sổ Smooth phải xuất hiện ngay cả khi Explorer còn bận. Luồng nền chờ tiến trình bảo vệ và khay hệ thống, kiểm tra mỗi 50 ms trong 20 giây đầu rồi mỗi giây. Chỉ khi cả hai sẵn sàng mới thay thanh gốc, nhận phím tắt và giữ chỗ trên màn hình.
- Đọc `%LOCALAPPDATA%\Smooth\logon.txt` sau khi bàn giao. Đối chiếu `pid` với tiến trình chạy `--logon`. Các mốc cùng tính bằng ms từ đầu chương trình. `paint_ms` ghi nhận vòng xử lý thông điệp sau lần vẽ đầu, `guard_ms` là lúc đã khởi chạy tiến trình bảo vệ, `tray_ms` là lúc luồng nền tìm được khay sau khi đã khởi chạy bảo vệ, `ready_ms` là lúc luồng giao diện nhận tín hiệu tiếp quản. Các mốc này không đo thời điểm màn hình vật lý quét xong. Không cộng chúng lại.
- Đo riêng từ khi tác vụ được gọi đến khi tiến trình được tạo, rồi từ lúc tiến trình bắt đầu đến lúc cập nhật `taskbar.txt`. Giữ cùng cấu hình khi so sánh. Ghi tải CPU trong đúng khoảng đo. Kiểm tra có đúng một tiến trình chính cùng một `--watch` theo dõi PID đó. Công cụ kiểm tra đợi tối đa 30 giây cho tiến trình bảo vệ của phiên đăng nhập mới rồi mới bắt đầu theo dõi độ ổn định 45 giây.
- Kiểm tra chỉ có một cách tự chạy. Khi Windows từ chối đăng ký tác vụ, mục Run cũ phải được giữ. Cập nhật không được bật lại mục đã tắt. Thử bật, tắt và gỡ trong hồ sơ thử, tránh chỉnh cách khởi động chung của máy.
- Đo sau đăng nhập thực tế cả khi dùng pin và cắm nguồn. Chạy tác vụ bằng tay chỉ kiểm tra đường mở ứng dụng khi Explorer đã sẵn sàng. Nếu quay về bản cũ chưa hỗ trợ `--logon`, tắt tự chạy trong bản mới trước, sau đó bật lại trong bản cũ.

## Mẫu bàn giao

```text
Bản mốc và ứng viên, SHA-256, phiên bản Windows, màn hình, DPI, số cửa sổ
Điểm chậm đã tái hiện, file sửa, cách quay lại
Kết quả fmt / clippy / test, số bài bỏ qua và lý do
Thư mục số đo, số cặp, lỗi vượt ngưỡng, kết quả đo lại
CPU và RAM lúc nghỉ, sau đóng, sau 90 giây, nhịp khung hình thật nếu có
Kiểm tra cập nhật, quay lui, hình ảnh, phần chưa thử
Tình trạng cài trên máy, commit và phát hành
```
