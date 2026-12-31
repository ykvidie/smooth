# Ô tự tạo: thiết kế

Ngày 2026-12-31 · nhánh `feature/own-tiles` · trạng thái: **đã duyệt**

## Mục đích

Tự thêm ô mới lên thanh Smooth mà không phải sửa mã hay build lại. Mỗi ô là vài dòng trong một file văn bản:
icon, chữ, và việc sẽ làm khi bấm. Chữ có thể cố định hoặc lấy từ script và tự cập nhật.

## Dùng như thế nào

File `%LOCALAPPDATA%\Smooth\tiles.toml`:

```toml
# Chỉ là nút bấm
[youtube]
name  = "YouTube"
icon  = '🎬'
click = 'https://youtube.com'

# Chữ lấy từ script, 5 phút chạy lại một lần
[gold]
name  = "Giá vàng"
icon  = 'C:\icons\gold.png'
run   = 'C:\scripts\gold.ps1'
every = 300
click = 'https://example.com/gia-vang'

# Chương trình bất kỳ, kèm tham số
[server]
name  = "Server"
text  = "…"
run   = ['python', 'C:\scripts\ping.py', '--short']
```

| Khóa | Nghĩa | Nếu bỏ trống |
|---|---|---|
| `[gold]` | mã của ô: chữ thường, số, gạch nối | bắt buộc |
| `name` | tên trong Cài đặt, chú thích và trình đọc màn hình | dùng mã của ô |
| `icon` | emoji hoặc đường dẫn ảnh (png, jpg, ico, webp, bmp) | không có icon |
| `text` | chữ cố định; nếu có `run` thì hiện cho tới khi script trả lời lần đầu | không có chữ |
| `run` | đường dẫn `.ps1` hoặc `.exe`, hay danh sách `[chương trình, tham số…]` | không chạy gì |
| `every` | số giây giữa hai lần chạy, thấp nhất 5 | 60 |
| `timeout` | số giây tối đa cho một lần chạy, từ 1 đến 60 | 10 |
| `click` | trang web, file, app, hay danh sách `[chương trình, tham số…]` | bấm thì chạy lại script |

`click` trỏ tới file `.ps1` thì script được chạy, không mở ra để sửa. File `.ps1` có chữ tiếng Việt phải lưu dạng *UTF-8 with BOM*,
vì Windows PowerShell đọc các file khác theo bảng mã cũ.

Đường dẫn đặt trong nháy đơn để không phải gõ đôi dấu `\`.

**Script trả lời thế nào:** dòng đầu in ra là chữ trên ô, các dòng sau là chú thích khi rê chuột. Ô rộng tối đa 180 đơn vị,
chữ dài hơn bị cắt bằng dấu `…`.

**Trên thanh:**

```
 ( 🎬 )  ( ◉ 84,2 tr )  ( 14:05 )  ( ———— pill ———— )  ( apps )
```

- Lưu file là ô mới hiện ra ngay, không cần khởi động lại. Ô mới nằm ở cuối hàng.
- Kéo thả để đổi chỗ như ô có sẵn. Vị trí được nhớ.
- Chuột phải: *Đổi icon…*, *Icon gốc* (icon đã chọn nằm trong `config.toml`, không ghi vào `tiles.toml`), *Chạy lại*, *Ẩn ô này*, *Mở tiles.toml*, rồi tới các mục chung của thanh.
- *Cài đặt → Thanh* có thêm mục *Ô của bạn*: công tắc cho từng ô, nút mở file, và lỗi của file nếu có.
- Thanh quá chật thì ô xa pill nhất tạm ẩn trước, như ô có sẵn.

## Quy tắc

1. **Script không được làm treo thanh.** Script chạy ở luồng khác, tối đa 4 cái cùng lúc, và một ô không bao giờ chạy
   chồng lên chính nó. Quá `timeout` thì script và mọi tiến trình con của nó bị dừng.
2. **Chỉ chạy khi nhìn thấy.** Ô bị ẩn, thanh bị ẩn hoặc đang chơi game toàn màn hình thì script nghỉ. Khi thanh hiện lại,
   ô nào quá hạn sẽ chạy ngay. Đây là quy tắc số 2 trong `docs/DESIGN.md`.
3. **Lỗi ở ô nào chỉ ô đó báo.** Script lỗi (mã thoát khác 0, quá giờ, không tìm thấy file, hoặc chỉ in ra lỗi mà không có câu trả lời) thì ô giữ chữ cũ, mờ đi
   và có dấu cảnh báo; rê chuột sẽ thấy lý do. Lần chạy sau vẫn đúng lịch.
4. **File sai không làm mất gì.** Một ô viết sai thì chỉ ô đó không hiện. Cả file không đọc được thì giữ các ô đang có.
   Cả hai trường hợp đều ghi lý do trong Cài đặt.
5. **Smooth không sửa những gì bạn đã viết trong `tiles.toml`.** Nút *Thêm shortcut* (bổ sung theo yêu cầu) chỉ thêm ô mới vào
   cuối file, và từ chối nếu file đang có lỗi. Khi chưa có file, Smooth tạo một file mẫu toàn ghi chú.
6. **Script chạy với quyền của bạn,** không hơn. Smooth không tự tải script nào. File `.ps1` chạy với
   `-NoProfile -ExecutionPolicy RemoteSigned`, nên script tải từ mạng mà chưa ký và chưa bỏ chặn sẽ không chạy.
7. **Thứ được mở bằng cú bấm sống độc lập:** không bị `timeout`, không tắt theo Smooth.

## Các cách đã cân nhắc

| Cách | Được | Mất |
|---|---|---|
| **A. File `tiles.toml` + script (đã chọn)** | Thêm, sửa ô không cần build; dùng ngôn ngữ nào cũng được | Smooth phải quản lý việc chạy script |
| B. Smooth chỉ đọc file dữ liệu do chương trình khác ghi, như *AI limits* đang làm | Ít mã nhất | Bạn phải tự hẹn giờ cho từng script |
| C. Mỗi ô viết thẳng bằng Rust | Vẽ được mọi thứ | Mỗi lần thêm ô lại phải sửa mã và build |

Bạn đã chọn A trong cuộc trò chuyện. C vẫn dùng được cho những thứ lớn hơn một ô.

**Vì sao là file riêng, không phải `config.toml`:** Smooth chỉ đọc `config.toml` lúc khởi động và ghi lại cả file mỗi khi
đổi cài đặt. Sửa tay lúc Smooth đang chạy sẽ bị ghi đè, ghi chú cũng mất.

## Chạm vào đâu

| Phần | Thay đổi |
|---|---|
| `core/src/tiles.rs` (mới) | đọc `tiles.toml`, kiểm tra từng ô, tách kết quả script, tính lần chạy kế; có test |
| `core/src/config.rs` | thêm loại ô `Island::Own(mã)`, ghi trong `bar.order` là `"own:gold"`; thêm `bar.own_hidden` cho ô bị ẩn |
| `platform/src/script.rs` (mới) | chạy script ẩn cửa sổ, giới hạn thời gian và 64 KB kết quả, dừng cả cây tiến trình bằng Job Object |
| `platform/src/apps.rs` | dùng lại phần theo dõi thư mục để biết khi file đổi |
| `shell`: `jobs`, `app`, `acts` | lịch chạy, nhận kết quả, bấm và chạy lại |
| `shell`: `views/bar`, `layout`, `views/menu`, `views/settings`, `uia`, `render` | vẽ ô, chỗ đứng, menu, Cài đặt, trình đọc màn hình, ảnh thử |
| `core/src/lang/*.txt` | chữ mới cho đủ các ngôn ngữ (có test bắt buộc) |

Không thêm thư viện mới, chỉ bật thêm phần Job Object của thư viện `windows` đang dùng.

**Các điểm cần cẩn thận:**
- `Island` hiện là danh sách cố định, được chép qua lại khắp nơi và dùng để đánh số cho trình đọc màn hình. Mã của ô tự tạo
  phải giữ kiểu này nhẹ như cũ, và số của ô không được đổi khi ô khác thêm vào hay mất đi.
- Ô có trong `bar.order` nhưng tạm thiếu trong `tiles.toml` thì không vẽ, nhưng giữ chỗ để khi quay lại vẫn đứng đúng vị trí.
- PowerShell 5.1 không in UTF-8 theo mặc định, nên chữ tiếng Việt sẽ hỏng. Với `.ps1`, Smooth tự đặt đầu ra là UTF-8. Chương trình
  khác phải tự in UTF-8.
- Bản Smooth không có tính năng này (0.6.0 hiện tại, hay bản từ repo gốc) không hiểu `"own:…"` và sẽ đưa thứ tự các ô về mặc định.
  Vì vậy sao lưu `config.toml` trước khi cài đè.

## Không làm trong bản đầu

- Bảng mở ra từ ô, biểu đồ, nhiều nút trong một ô, màu do script chọn.
- Tạo ô bằng form trong Cài đặt.
- Chạy script với quyền admin.
- Chia sẻ hay tải ô từ mạng.

## Thế nào là xong

- Test trong `core`: đọc file đúng và sai, giới hạn các số, giữ thứ tự ô, ghi rồi đọc lại `config.toml`, tách kết quả script.
- Test chạy script thật: trả lời đúng, tiếng Việt có dấu, mã lỗi, quá giờ thì tiến trình con cũng bị dừng, kết quả quá lớn.
- `cargo fmt`, `clippy`, `cargo test` như `CONTRIBUTING.md`, và ảnh `--render` nền tối, nền sáng, tiếng Đức.
- Chạy `--try` với thư mục dữ liệu riêng cùng ba ô mẫu ở trên; đo CPU lúc rảnh có và không có ô tự tạo.
- Chỉ cài đè bản đang dùng sau khi bạn đã xem bản thử.
