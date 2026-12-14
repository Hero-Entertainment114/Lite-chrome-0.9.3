# LiteChrome Hybrid 0.9.3 — Smoothness-focused WebView2 Core

Nhánh này ưu tiên giảm RAM và dung lượng build. **Servo Lab tạm dừng** vì chi phí build lớn trong khi chưa chứng minh được lợi thế hiệu năng trên máy mục tiêu. LiteChrome 0.9.3 hiện dùng WebView2 làm engine rendering; phần “Hybrid” ở giai đoạn này là Browser Core viết bằng Rust điều phối vòng đời tab, bộ nhớ, profile và UI. Không tuyên bố đây đã là bản tích hợp hai engine.

## Mục tiêu đo lường

Baseline do người dùng đo: khoảng **1.080 MB**. Các mốc tương ứng:

- Giảm 35%: **702 MB**.
- Giảm 50%: **540 MB**.
- Kết quả WebView2 trước đó do người dùng báo: khoảng **880 MB** trong một lượt đo.
- Các workload người dùng báo ở bản tối ưu: Google 1 tab 100–150 MB; website thường 100–200 MB; 5 tab Google 200–400 MB; 10 tab Google 200–450 MB; website nặng 400–550 MB; 3 video YouTube 4K có âm thanh 500–800 MB.
- Người dùng quan sát mỗi tab ngủ đông giảm khoảng 100–200 MB và mức tăng sau 30 phút là 20–70 MB. Đây là số đo/ước lượng do người dùng cung cấp; chưa rõ là Working Set hay Private Bytes, nên chưa thể so trực tiếp nếu baseline dùng metric khác.

Đây là mục tiêu benchmark, không phải kết quả đã đạt. Phải dùng cùng workload và cùng định nghĩa RAM (Working Set hoặc Private Bytes) khi so sánh.

## Thay đổi từ 0.9.2 đến 0.9.3

### 1. WebView2 memory target và tab ấm

- Pin Wry ở `=0.47.2`, phiên bản có `WebViewExtWindows::set_memory_usage_level`.
- Tab đang hoạt động luôn ở `Normal`.
- Trên máy 8 GiB khỏe mạnh, giữ tối đa 3 WebView nội dung: tab đang hoạt động, tab nền gần nhất ở `Normal`, và thêm một tab nền gần đây ở `Low`.
- Trên máy có ngân sách 4 WebView, giữ tối đa 2 tab nền gần đây ở `Normal` và 1 tab gần đây ở `Low`.
- Khi áp lực RAM tăng, ngân sách hạ xuống 2 hoặc 1.
- Đây là hint best-effort của WebView2 Runtime 114+, không phải giới hạn RAM cứng. Việc đưa tab về `Normal` có thể làm tăng RAM nhưng giúp giảm độ trễ khi quay lại tab gần đây.
- Không kết hợp API này với `TrySuspendAsync`/`Resume`.
- Không tắt JavaScript/JIT, không giảm độ phân giải ảnh, không ép tắt GPU.

### 2. Ngân sách WebView nội dung thích ứng

Ngân sách là số WebView nội dung còn sống được phép giữ, không phải giới hạn tuyệt đối của tổng RAM:

- Máy đến 4 GiB: tối đa 2 trong điều kiện khỏe.
- Máy trên 4 đến 8 GiB: tối đa 3 trong điều kiện khỏe.
- Máy trên 8 đến 16 GiB: tối đa 4.
- Áp lực RAM toàn hệ thống hoặc RAM khả dụng thấp có thể hạ ngân sách xuống 3, 2 hoặc 1.
- Windows không đọc được trạng thái bộ nhớ: dùng fallback thận trọng 2.
- Chính sách được xét ngay khi chuyển tab, khi tạo tab và theo chu kỳ 20 giây.

Tab đang phát media và trang nội bộ được bảo vệ; vì thế số WebView thực tế vẫn có thể vượt ngân sách trong những trường hợp này. Trang chưa gửi trạng thái media ban đầu trên các website media đã biết sẽ được bảo vệ tạm thời. Tab ghim vẫn giữ vị trí ghim nhưng có thể bị discard.

Khi discard, WebView bị đóng và tạo lại khi người dùng quay lại. Form chưa gửi, JavaScript heap, trạng thái ứng dụng web và vị trí cuộn có thể không khôi phục hoàn toàn. Để cân bằng độ mượt và RAM, tab nền gần nhất trên máy 8 GiB khỏe được giữ ở `Normal`, tab nền kế tiếp ở `Low`; các tab cũ hơn mới bị discard.

### 3. Giảm WebView dành cho giao diện ứng dụng

- Toolbar và menu dùng chung một `WebContext` riêng, không chia sẻ cookie với profile duyệt web thường hoặc ẩn danh.
- Menu WebView chỉ được tạo khi menu mở và bị drop khi menu đóng/mất focus.
- Không còn giữ một menu renderer ẩn trong suốt phiên sử dụng.
- Toolbar vẫn là một WebView riêng; chuyển toolbar sang native Rust UI là hướng tối ưu RAM tiếp theo nhưng cần tái cấu trúc giao diện lớn hơn, chưa thực hiện trong 0.9.3.

### 4. Theo dõi media ít tốn CPU hơn

- Theo dõi sự kiện `play`, `pause`, `ended`, `emptied` thay vì quét DOM liên tục.
- Gửi trạng thái ban đầu để phân biệt trang media đang phát với trang đã tạm dừng.
- Tab thật sự đang phát media được đưa về memory target `Normal` và không bị discard bởi chính sách nền.

### 5. Giảm jank, chi phí DOM và IPC

- AdBlock không còn monkey-patch toàn cục `document.createElement` và `Element.prototype.setAttribute`, vốn là API được các SPA lớn gọi thường xuyên.
- Chặn URL qua setter/`setAttribute` chuyên biệt của `script`, `iframe`, `img`; MutationObserver đưa node vào hàng đợi giới hạn; xử lý tối đa 48 node trong idle callback (fallback setTimeout), dùng cursor thay vì `Array.shift()`.
- Toolbar chỉ rebuild danh sách tab/dấu trang khi signature thay đổi.
- Rust bỏ qua `evaluate_script` đồng bộ hóa toolbar nếu payload trạng thái không thay đổi.
- Gợi ý tìm kiếm đã debounce và chỉ gửi IPC khi trạng thái mở/đóng thay đổi.

### 6. Độ mượt và UI/UX

- Tab strip dùng keyed DOM updates: khi chỉ đổi tab đang hoạt động, chỉ cập nhật class thay vì dựng lại toàn bộ tab nodes.
- Right-click tab mở context menu theo hành vi trình duyệt quen thuộc: ghim/bỏ ghim, nhân đôi, đóng tab hoặc đóng các tab khác.
- Thêm tooltip tab gồm tiêu đề và URL.
- Ghim tab tự động đưa tab vào nhóm ghim ở đầu thanh tab; bỏ ghim đưa tab về sau nhóm ghim.
- Khi đóng tab đang hoạt động, chọn tab liền kề thay vì luôn nhảy về tab cuối cùng.

### 7. Sửa lỗi UI/tính năng

- Sửa xung đột phím `Ctrl+Shift+E`: trước đây bị nhánh `Ctrl+E` bắt trước, khiến phím mở URL thay vì trang tiện ích.
- Sửa kéo thả tab: tab được chèn trước đúng tab đích khi di chuyển xuôi hoặc ngược.
- Làm rõ `0` ở cấu hình tự ngủ chỉ tắt hẹn giờ, không tắt ngân sách RAM thích ứng.
- Sửa nhãn Ctrl+Shift+R: `location.reload(true)` không đảm bảo bỏ HTTP cache trên WebView2 hiện đại; hành vi hiện tại là reload thông thường và UI nói rõ giới hạn.

### 8. Dung lượng và chi phí build

- Cargo mặc định chỉ chạy 1 job để giảm peak RAM khi biên dịch.
- Tắt incremental compilation và debug symbols để giảm dữ liệu build phụ.
- Release dùng `opt-level=2`, không bật full LTO để tránh tăng chi phí link và RAM build.
- Không thêm crate allocator hoặc Servo dependency mới trong nhánh này.
- Có thể đặt `CARGO_TARGET_DIR` sang ổ khác. `CARGO_HOME` và `RUSTUP_HOME` được giữ ở vị trí hiện tại trừ khi người dùng chủ động chuyển cả cache/toolchain.

Các tùy chọn trên giảm dữ liệu phụ và áp lực build; chúng không thể loại bỏ dung lượng cần thiết để biên dịch các dependency Wry/WebView2.

## Build trên Windows

Cần Rust/Cargo, linker Windows phù hợp và Microsoft Edge WebView2 Runtime.

Build debug với một job và chuyển `target` sang ổ khác:

```powershell
.\scripts\build.ps1 -Jobs 1 -TargetDir "E:\LiteChromeBuild\target"
```

Chạy unit test:

```powershell
.\scripts\build.ps1 -Test -Jobs 1 -TargetDir "E:\LiteChromeBuild\target"
```

Build release để benchmark:

```powershell
.\scripts\build.ps1 -Release -Jobs 1 -TargetDir "E:\LiteChromeBuild\target"
```

Script kiểm tra dung lượng trống trước khi build (mặc định 4 GB). Có thể điều chỉnh ngưỡng kiểm tra, nhưng không nên ép build trên ổ gần đầy:

```powershell
.\scripts\build.ps1 -Release -Jobs 1 -MinFreeGB 3 `
  -TargetDir "E:\LiteChromeBuild\target"
```

Không cần chuyển `CARGO_HOME` hoặc `RUSTUP_HOME` nếu chúng đã có sẵn trên máy. Nếu chuyển `RUSTUP_HOME`, phải bảo đảm toolchain thực sự đã được cài trong vị trí mới.

Xem dung lượng artifact:

```powershell
.\scripts\target-size.ps1 -TargetDir "E:\LiteChromeBuild\target"
```

Dọn riêng build artifact (chấp nhận phải build lại):

```powershell
.\scripts\clean-build.ps1 -TargetDir "E:\LiteChromeBuild\target"
```

## Đo RAM đúng cách

Mở LiteChrome, sau đó chạy trong PowerShell:

```powershell
.\scripts\measure-memory.ps1 -DurationSeconds 30 -CsvPath .\memory-idle.csv
```

Chạy lại trong khi thực hiện cùng workload (cùng số tab, cùng website, video, thời gian chờ):

```powershell
.\scripts\measure-memory.ps1 -DurationSeconds 60 -CsvPath .\memory-workload.csv
```

Xem phân rã theo từng tiến trình:

```powershell
.\scripts\measure-memory.ps1 -DurationSeconds 0
```

Script cộng bộ nhớ của LiteChrome và tiến trình con WebView2 được tìm qua cây tiến trình. Ghi nhận `TotalWorkingSetMB`, `TotalPrivateMB` và CPU tổng đã chuẩn hóa theo số logical processor:

- Working Set gần với RAM đang cư trú nhưng có thể đếm trùng các trang bộ nhớ dùng chung giữa tiến trình.
- Private Bytes phản ánh bộ nhớ commit riêng của tiến trình, không đồng nghĩa hoàn toàn với RAM vật lý.
- CPU tổng là mức sử dụng trung bình trong khoảng giữa hai mẫu, chuẩn hóa tối đa 100% theo toàn bộ logical processor; đây không phải frame-time.

Khi so sánh với số đo 1.080 MB trước đây, hãy dùng cùng một chỉ số như lần đo cũ. Nên lưu cả hai chỉ số để hiểu rõ hơn.

## Giới hạn và rủi ro

- `MemoryUsageLevel::Low` chỉ là yêu cầu best-effort; WebView2 Runtime có thể không hỗ trợ hoặc không thu hồi được nhiều bộ nhớ trong workload cụ thể.
- Dù giữ 3 WebView nội dung trên máy 8 GiB khỏe, các tab cũ hơn vẫn có thể bị discard; quay lại có thể tải trang lại và mất trạng thái chưa lưu.
- AdBlock hiện vẫn là bộ lọc heuristic ở tầng JavaScript, không thay thế network request filter hoàn chỉnh; việc giảm hook toàn cục có thể khiến một số dạng quảng cáo động lọt qua.
- Chuyển đổi profile và khôi phục tab giữa các profile cần được kiểm tra sâu hơn trước khi coi là cô lập dữ liệu tương đương Chrome. Không dùng profile hiện tại như ranh giới bảo mật cho dữ liệu nhạy cảm.
- Tab phát media và trang nội bộ được ưu tiên giữ lại; nhiều tab thuộc nhóm này có thể vượt ngân sách.
- Tổng RAM còn chịu ảnh hưởng của tiến trình GPU, renderer, utility, cache và các vùng nhớ dùng chung của WebView2.
- Chưa có benchmark Windows trong môi trường đóng gói này. Không khẳng định đã đạt mức giảm 35–50% trước khi chạy đo thực tế.
- Trình quản lý mật khẩu kế thừa vẫn dùng cơ chế XOR/FNV tự viết, không an toàn để lưu mật khẩu thật. Xem `AUDIT_REPORT.md`.

## Trạng thái kiểm thử

Đã kiểm tra cú pháp JavaScript của toolbar, menu, internal page, AdBlock và page bridge bằng Node.js; đã đọc Cargo.toml bằng Python tomllib và kiểm tra cấu trúc ZIP. Môi trường đóng gói không có `cargo`, `rustc` hoặc PowerShell; vì vậy chưa chạy được `cargo check`, `cargo test`, PowerShell parser hay benchmark WebView2 trên Windows. Cần kiểm chứng trên máy Windows trước khi coi đây là bản phát hành ổn định.
