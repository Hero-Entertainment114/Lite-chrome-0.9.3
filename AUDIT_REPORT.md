# Báo cáo kiểm tra và sửa lỗi LiteChrome v0.8.1

**Ngày kiểm tra:** 12/12/2026
**Phạm vi:** RAM/tab nền, độ ổn định khi chuyển tab, IPC từ website, AdBlock, tên file tải xuống và bố cục trang nội bộ.

## 1. Kiến trúc hiện tại

Dự án sử dụng Rust + Tao + Wry. Trên Windows, nội dung website được hiển thị bằng WebView2 của Microsoft Edge. Đây là một trình duyệt dạng shell dùng engine hệ thống, không phải bản Chromium độc lập. Mỗi tab có một WebView; các tab có thể dùng chung WebContext theo hồ sơ.

Vì vậy, tối ưu RAM chủ yếu đến từ giảm số WebView sống đồng thời và hạn chế JavaScript chạy nền. Không thể khẳng định mức RAM cố định chỉ dựa vào mã nguồn, vì mỗi website có thể sinh nhiều tiến trình renderer/utility và tải các tài nguyên khác nhau.

## 2. Các lỗi/điểm yếu đã xử lý

| Khu vực | Vấn đề phát hiện | Thay đổi |
|---|---|---|
| Tự ngủ tab | Tự ngủ chỉ được gọi khi có một số thao tác tab. Event loop chờ sự kiện nên tab nền có thể không bao giờ được xét ngủ nếu người dùng ngừng thao tác. | Thêm lịch kiểm tra mỗi 20 giây bằng `ControlFlow::WaitUntil`. |
| RAM tab nền | Không có giới hạn cứng số WebView thông thường được giữ sống. | Đặt giới hạn mặc định 4 WebView thông thường; ưu tiên giữ tab ghim, đang phát media và trang nội bộ. |
| Thời điểm hoạt động | Một số luồng mở tab mới ẩn tab cũ nhưng không cập nhật `last_active_epoch`. | Chuẩn hoá qua `hide_active_tab()` và cập nhật timestamp cho tab vừa rời. |
| Chuyển tab đang ngủ | Nếu tạo WebView mới thất bại, `active_id` có thể trỏ sang tab chưa có WebView, trong khi tab cũ đã bị ẩn. | Chỉ chuyển active sau khi tạo WebView thành công; khi thất bại, khôi phục tab trước. |
| Mở tab mới | Các nhánh tạo tab mới/popup/tab khôi phục/đăng nhập có thể để vùng nội dung trắng nếu khởi tạo WebView thất bại. | Khôi phục khả năng hiển thị tab cũ; khi khôi phục tab đóng thất bại, đưa mục đó trở lại danh sách tab đã đóng. |
| Theo dõi media | Script của mỗi trang quét tất cả `video/audio` theo chu kỳ 2,5 giây. | Thay bằng event listener bắt sự kiện media, giảm hoạt động polling liên tục. |
| IPC website | WebView website có thể gửi trực tiếp nhiều lệnh IPC nội bộ, bao gồm lệnh quản lý dữ liệu/mật khẩu/extension/hồ sơ. | Thêm allowlist cho IPC website. Các lệnh nhạy cảm chỉ được nhận từ toolbar/trang nội bộ. Sự kiện media/SPA/báo cáo AdBlock được ràng buộc theo tab ID; website không thể chỉ định URL mở tab mới hoặc yêu cầu mở tab ẩn danh qua IPC. |
| AdBlock fetch | Trả `new Response('', {status:204})`, không hợp lệ với status 204 vì response không được có body. | Dùng `new Response(null, {status:204})`. |
| AdBlock hostname | Dùng kiểm tra chuỗi trong URL có thể chặn nhầm khi hostname không phải domain quảng cáo. | Phân tích URL và so khớp hostname chính xác/subdomain. |
| AdBlock runtime | Trạng thái bật/tắt không được đồng bộ đầy đủ với tất cả WebView đã tồn tại hoặc trang còn đang tải. | Thêm hàm điều khiển runtime và áp dụng khi thay đổi cài đặt/sau khi trang tải xong. |
| YouTube AdSkip | Timer chạy thường xuyên kể cả khi trang bị ẩn. | Giảm chu kỳ kiểm tra xuống 1 giây và dừng khi trang không hiển thị hoặc AdBlock tắt. |
| Gợi ý omnibox | Kết quả Google Suggest cũ có thể đến sau và thay kết quả của truy vấn mới. | Gắn kết quả với query hiện hành; bỏ phản hồi đã lỗi thời. |
| Trang nội bộ | Body và vùng cuộn có thể tràn/cắt, đặc biệt ở cửa sổ thấp/hẹp. | Chốt chiều cao, `min-width/min-height`, cuộn riêng cho sidebar/main và thêm breakpoint. |
| Tải xuống | Tên file lấy từ URL có thể chứa ký tự không hợp lệ trong đường dẫn Windows. | Làm sạch ký tự điều khiển và ký tự cấm, cắt dấu chấm/khoảng trắng ở hai đầu, thêm tên dự phòng. |
| Cài đặt launcher | Các tuỳ chọn GPU/renderer/tải ảnh dễ bị hiểu nhầm là áp dụng lên WebView2 hiện tại. | Chỉnh nhãn và giải thích rõ chỉ áp dụng cho Chrome/Chromium ngoài. |

## 3. Những điểm chưa giải quyết, cần ưu tiên ở lượt tiếp theo

### P0: Trình quản lý mật khẩu chưa an toàn

`src/passwords.rs` dùng XOR-stream dựa trên FNV tự viết và hàm hash master password tự chế, không có KDF chậm chuyên dụng, không có salt/nonce đúng chuẩn và không có authenticated encryption. Khi chưa đặt Master Password, khóa cục bộ nằm cố định trong mã nguồn. Không nên lưu mật khẩu thật ở phiên bản này. Cần thiết kế chuyển đổi dữ liệu sang Argon2id + AES-GCM hoặc ChaCha20-Poly1305, có versioning và migration.

### P1: Do Not Track chưa được áp dụng

Giá trị `do_not_track` được lưu/đọc trong cấu hình nhưng chưa được đưa vào HTTP request header. Nhãn UI đã được sửa để không tuyên bố rằng trình duyệt đang gửi header DNT.

### P1: Ngủ tab đánh đổi trạng thái trang

Khi ngủ tab, `WebView` bị huỷ (`Option<WebView> = None`) và được tạo mới khi quay lại. Trang được tải lại từ URL, do đó có thể mất form chưa gửi, trạng thái SPA, vị trí cuộn và phiên thao tác trong RAM. Muốn khôi phục trạng thái cần thiết kế snapshot/restore riêng, không thể đảm bảo chỉ bằng việc tái tạo WebView.

### P1: Giới hạn WebView không phải giới hạn RAM

Con số 4 là số WebView thường còn hoạt động, không phải trần RAM. Tab đang phát media, tab ghim và tab nội bộ được bảo vệ nên tổng có thể vượt 4. Mỗi WebView cũng có thể kéo theo nhiều tiến trình engine.

### P2: AdBlock cần kiểm thử tương thích

Bộ lọc hiện dựa vào một danh sách domain và các hook JavaScript/CSS. Nó không có khả năng lọc tương đương danh sách filter chuyên dụng; một số trang có thể hỏng chức năng hoặc lọt quảng cáo. Cần có whitelist/diagnostic và test trên các website phổ biến.

### P2: Launcher options không tối ưu tiến trình nhúng

Các tùy chọn renderer limit, GPU và tải ảnh tác động tiến trình Chrome/Chromium ngoài được launcher khởi chạy. Chúng không phải thiết lập hiệu năng cho WebView2 hiện tại.

## 4. Kết quả kiểm tra trong môi trường sửa

- **Đạt:** `node --check` trên 5 nhóm script JavaScript: toolbar, internal page, menu, page shortcut/media bridge và AdBlock.
- **Đã rà soát mã:** event loop hẹn giờ, giới hạn WebView, IPC allowlist, xử lý lỗi khi tạo tab, nhánh bật/tắt AdBlock và responsive CSS.
- **Chưa thực hiện được:** `cargo check`, `cargo test`, `cargo build --release`, đo RAM CPU thực tế và kiểm thử giao diện WebView2. Môi trường hiện tại không có `rustc`/`cargo`, không có runtime WebView2 Windows. Thử chụp preview HTML bằng Chromium headless cũng không thành công trong môi trường này.

## 5. Khuyến nghị kiểm thử thủ công trên Windows

1. Mở khoảng 10 tab website khác nhau, để ứng dụng nhàn rỗi quá thời gian tự ngủ; xác nhận tab nền chuyển trạng thái ngủ trong tối đa khoảng một chu kỳ kiểm tra tiếp theo.
2. Chuyển qua lại giữa tab sống và tab ngủ; xác nhận toolbar, URL, tiêu đề, trạng thái tab và vùng nội dung khớp nhau.
3. Mở video/audio ở tab nền; xác nhận tab đang phát không bị ngủ. Tạm dừng media rồi kiểm tra lại chính sách ngủ.
4. Bật/tắt AdBlock trên trang đang mở; xác nhận thay đổi có hiệu lực mà không cần đóng tab. Kiểm tra YouTube, trang tin tức và trang thương mại.
5. Thử cửa sổ kích thước nhỏ và thay đổi DPI/scale Windows; kiểm tra toolbar, gợi ý tìm kiếm, sidebar và thanh cuộn trang nội bộ.
6. Theo dõi Task Manager: chụp số liệu RAM trước/sau khi ngủ tab và sau khi đánh thức nhiều tab. So sánh cùng một tập URL, cùng thời gian chờ và cùng trạng thái media.

## Kết luận

Bản v0.8.1 xử lý được các lỗi logic rõ ràng liên quan đến việc tự ngủ không được kích hoạt định kỳ, polling media, khởi tạo lại tab thất bại, IPC từ website, đồng bộ AdBlock, gợi ý tìm kiếm bị lỗi thời và bố cục trang nội bộ. Tuy nhiên, chưa thể khẳng định hiệu năng RAM/độ mượt thực tế hoặc phát hành an toàn trước khi biên dịch và chạy thử trên Windows với WebView2. Vấn đề mã hóa mật khẩu là rủi ro bảo mật cần xử lý riêng trước khi xem LiteChrome là trình duyệt dùng hằng ngày.
