# pgAdmin-RS — Đặc tả Thiết kế & Danh sách Tính năng

Ứng dụng PostgreSQL Client gọn nhẹ, hiệu năng cao viết bằng **Rust**, tối ưu cho **macOS Apple Silicon (M4)**, lấy cảm hứng trực tiếp từ giao diện của **pgAdmin 4** nhưng lược bỏ các thành phần nặng nề (Python/Web server/Electron) để tập trung vào tốc độ, độ ổn định và trải nghiệm làm việc cốt lõi.

---

## 1. Mục tiêu & Nguyên tắc Thiết kế

- **Nhẹ & Nhanh (Native Apple Silicon):** Biên dịch native `aarch64-apple-darwin`, khởi động tức thì, tiêu thụ RAM thấp (< 50–80 MB khi nhàn rỗi), render mượt mà 120Hz (ProMotion) qua GPU Metal.
- **Giao diện quen thuộc giống pgAdmin 4:** Giữ nguyên bố cục trực quan gồm Activity Bar bên trái, Object Explorer dạng cây, vùng làm việc đa tab bên phải, Modal cấu hình Server nhiều tab, và Query Tool chia đôi Editor / Data Output.
- **Tính năng tinh gọn, đúng trọng tâm:** Tập trung vào quản lý Server, kết nối an toàn (lưu mật khẩu, phương thức xác thực, SSH Tunnel), duyệt cấu trúc DB (Databases → Schemas → Tables), và viết/chạy SQL Query xem kết quả dạng bảng.

---

## 2. Kiến trúc & Công nghệ Đề xuất (Rust Stack)

| Thành phần | Crate / Công nghệ | Lý do lựa chọn |
| :--- | :--- | :--- |
| **GUI Framework** | `eframe` + `egui` (backend `wgpu` / Metal) | Pure Rust, nhẹ, hỗ trợ tốt split-pane, tree view, tab docking, virtualized table (`egui_extras::TableBuilder`) cho hàng chục nghìn dòng mà không giật lag. |
| **Async Runtime** | `tokio` | Thực thi kết nối DB, SSH tunnel và chạy SQL bất đồng bộ ở background thread, không làm treo giao diện UI. |
| **PostgreSQL Driver** | `tokio-postgres` + `tokio-postgres-rustls` + `rustls` | Hỗ trợ đầy đủ giao thức PostgreSQL, SCRAM-SHA-256, MD5, TLS/SSL mà không phụ thuộc thư viện OpenSSL hệ thống. |
| **SSH Tunnel** | `russh` + `russh-keys` | Thư viện SSH2 thuần Rust chạy trên `tokio`, hỗ trợ port forwarding cục bộ, xác thực Password và Identity File (RSA, Ed25519, ECDSA + passphrase), Keep-Alive. |
| **Lưu mật khẩu an toàn** | `keyring` (macOS Keychain) | Lưu mật khẩu DB và SSH vào **macOS Keychain** thay vì lưu plain-text trên ổ đĩa. |
| **Lưu cấu hình** | `serde` + `serde_json` / `toml` | Lưu danh sách Server, lịch sử Query tại `~/Library/Application Support/pgadmin-rs/`. |
| **File Picker** | `rfd` (Rusty File Dialogs) | Hộp thoại chọn file native của macOS cho Identity file (`.pem`, `.key`, `id_ed25519`), mở/lưu file `.sql`, xuất `.csv`. |

---

## 3. Thiết kế Giao diện (UI/UX — Mô phỏng pgAdmin 4)

Bố cục cửa sổ chính gồm 5 khu vực chính:

1. **Activity Bar (Thanh dọc ngoài cùng bên trái):**
   - Biểu tượng **Object Explorer** (bật/tắt cây thư mục bên trái).
   - Biểu tượng **Query Tool** (mở nhanh tab SQL mới cho DB đang chọn).
   - Biểu tượng **Add New Server** (mở nhanh modal thêm Server).
   - Biểu tượng **Settings** (dưới cùng: cấu hình theme Sáng/Tối, font size editor, giới hạn dòng mặc định).

2. **Object Explorer (Panel bên trái, có thể kéo giãn độ rộng):**
   - Thanh tiêu đề `Object Explorer` kèm các nút nhanh: **Add Server**, **Refresh**, **Filter/Search**, **Open Query Tool**.
   - Cây thư mục phân cấp tinh gọn:
     ```text
     Servers (N)
     ├── [Icon trạng thái] server_name_1
     │   └── Databases (M)
     │       ├── postgres
     │       └── clx4
     │           └── Schemas (K)
     │               └── public
     │                   ├── Tables (T)
     │                   │   ├── sale_order
     │                   │   │   ├── Columns (id [PK] integer, ...)
     │                   │   │   └── Indexes
     │                   │   └── ...
     │                   └── Views (V)
     └── [Icon trạng thái] server_name_2
     ```
   - Hỗ trợ **Click chuột phải (Context Menu)** trên từng node:
     - Trên `Servers`: Add Server...
     - Trên `Server`: Connect / Disconnect, Properties (Edit), Delete Server, Refresh.
     - Trên `Database`: Query Tool, Refresh.
     - Trên `Table`: View/Edit Data (Top 100 Rows), Query Tool, Copy Table Name, Refresh.

3. **Main Workspace (Vùng làm việc đa Tab bên phải):**
   - **Tab Welcome / Dashboard:** Hiển thị khi chưa mở query nào hoặc khi chọn Server/DB:
     - Quick Links: `Add New Server`, danh sách Server kết nối gần đây.
     - Thông tin cơ bản khi đã kết nối Server (PostgreSQL version, host, database đang chọn, danh sách kết nối đang mở).
   - **Tab Query Tool (`db_name/user@server_name`):**
     - **Connection Bar:** Hiển thị hoặc cho phép chuyển nhanh kết nối DB, nút Refresh kết nối.
     - **Toolbar:**
       - `Open SQL` (mở file `.sql`), `Save SQL` (lưu file `.sql`).
       - `Row Limit` dropdown (`No limit`, `100`, `500`, `1000`, `5000`).
       - `Execute (▶)` (phím tắt `Cmd + Enter` hoặc `F5`), `Cancel/Stop (■)` (hủy query đang chạy).
       - `Clear` / `Format SQL` cơ bản.
     - **Sub-tabs vùng trên:** `Query` (SQL Editor có đánh số dòng, highlight từ khóa SQL, chọn đoạn code để chạy phần được bôi đen) | `Query History` (lịch sử các câu lệnh đã chạy kèm thời gian & trạng thái).
     - **Thanh kéo chia đôi (Splitter)** giữa Editor và Output.
     - **Sub-tabs vùng dưới (Output):**
       - `Data Output`: Bảng dữ liệu ảo hóa (hỗ trợ cuộn mượt với dữ liệu lớn), header hiển thị tên cột + kiểu dữ liệu + `[PK]`, giá trị `NULL` hiển thị `[null]` màu xám nhạt, đánh số thứ tự dòng, thanh phân trang / tổng số dòng, nút **Export CSV / JSON** và **Copy cell/row**.
       - `Messages`: Hiển thị thông báo từ PostgreSQL (số dòng ảnh hưởng `SELECT 115`, thời gian thực thi `42 ms`, hoặc chi tiết lỗi SQL kèm vị trí lỗi).

4. **Modal Cấu hình Server (Add / Edit Server):**
   - Giữ phong cách modal nhiều tab của pgAdmin 4, tinh gọn thành 4 tab:
     - **Tab `General`:** `Name`, `Server Group` (tùy chọn), `Color Tag` (nhận diện nhanh production/local), `Comments`.
     - **Tab `Connection`:**
       - `Host name / address`
       - `Port` (mặc định `5432`)
       - `Maintenance database` (mặc định `postgres`)
       - `Username`
       - `Authentication Method`: `Password` | `Trust / No Password` | `SSL Certificate`
       - `Password` (ô nhập ẩn có nút hiện/ẩn) + Toggle `Save password` (lưu vào macOS Keychain)
       - `SSL Mode`: `Disable`, `Allow`, `Prefer`, `Require`, `Verify-CA`, `Verify-Full` (+ chọn file CA cert / Client cert / Client key nếu cần).
       - Nút **Test Connection** ngay trong modal trước khi bấm Save.
     - **Tab `SSH Tunnel`:**
       - Toggle `Use SSH tunneling`
       - `Tunnel host`
       - `Tunnel port` (mặc định `22`)
       - `Username`
       - `Authentication`: Segmented control `Password` | `Identity file`
       - Ô nhập `Password` (nếu chọn Password) hoặc `Identity file` + nút chọn file + `Passphrase` (nếu chọn Identity file) + Toggle `Save SSH password / passphrase`.
       - `Keep alive (seconds)` (mặc định `0` hoặc `30`).
     - **Tab `Advanced`:** `Connection timeout (s)`, `Query timeout (s)`, `Show system schemas` (pg_catalog, information_schema).

5. **Status Bar (Thanh trạng thái dưới cùng):**
   - Bên trái: Breadcrumb đường dẫn node đang chọn (ví dụ: `Servers > local > clx4 > public > sale_order`).
   - Bên phải: Tổng số dòng trả về (`Total rows: 115`), thời gian chạy (`42 ms`), vị trí con trỏ trong editor (`Ln 1, Col 1`).

---

## 4. Danh sách Tính năng Chi tiết

### Giai đoạn 1 — Core MVP (Đáp ứng đầy đủ nhu cầu cốt lõi)

#### A. Quản lý Server & Kết nối
1. **Thêm / Sửa / Xóa Server** với đầy đủ thông tin: Name, Host/Address, Port, Database Name, Username, Password.
2. **Đa dạng phương thức xác thực:**
   - Username + Password (SCRAM-SHA-256 / MD5).
   - Trust / Không cần mật khẩu (cho local dev).
   - SSL/TLS Modes (`Disable`, `Prefer`, `Require`, `Verify-CA`, `Verify-Full`) kèm hỗ trợ chọn file chứng chỉ (`sslrootcert`, `sslcert`, `sslkey`).
3. **Lưu mật khẩu an toàn:** Tích hợp **macOS Keychain** để lưu mật khẩu DB và SSH khi bật `Save password` (nếu không bật sẽ hỏi mật khẩu khi kết nối).
4. **SSH Tunneling tích hợp:**
   - Bật/tắt SSH Tunnel cho từng Server.
   - Hỗ trợ xác thực SSH bằng **Password** hoặc **Identity File** (SSH private key + passphrase).
   - Tự động mở local port forward ngẫu nhiên, định tuyến kết nối PostgreSQL qua tunnel và tự động đóng tunnel khi ngắt kết nối Server.
   - Hỗ trợ `Keep alive (seconds)` để giữ kết nối không bị rớt.
5. **Test Connection:** Kiểm tra kết nối trực tiếp (bao gồm cả SSH Tunnel nếu bật) trước khi lưu cấu hình.

#### B. Object Explorer (Duyệt cấu trúc Database)
6. **Kết nối & Ngắt kết nối Server** trực tiếp từ cây thư mục (lazy-load dữ liệu để nhẹ và nhanh).
7. **Liệt kê danh sách Databases** trong Server (ẩn/hiện template DBs theo tùy chọn).
8. **Liệt kê danh sách Schemas** trong từng Database (mặc định `public` và các user schemas; tùy chọn hiện system schemas).
9. **Liệt kê Tables & Views** trong từng Schema.
10. **Xem nhanh cấu trúc Bảng:** Mở rộng node Table để xem danh sách **Columns** (tên cột, kiểu dữ liệu, nullable, `[PK]`) và **Indexes**.
11. **Tìm kiếm / Lọc nhanh (Filter)** trên cây Object Explorer theo tên Server, DB hoặc Table.

#### C. SQL Query Tool & Data Output
12. **Quản lý nhiều Tab Query Tool** song song (có thể mở nhiều tab trên cùng 1 DB hoặc nhiều DB/Server khác nhau).
13. **SQL Editor:**
    - Đánh số dòng (Line numbers).
    - Tô màu cú pháp SQL (Syntax highlighting cho keywords, strings, numbers, comments).
    - Chạy toàn bộ script hoặc **chỉ chạy đoạn SQL đang bôi đen**.
    - Phím tắt chuẩn macOS: `Cmd + Enter` (hoặc `F5`) để chạy, `Cmd + S` để lưu file, `Cmd + O` để mở file.
14. **Thực thi & Hủy Query (Async Execution):**
    - Chạy bất đồng bộ không khóa UI, hiển thị spinner thời gian thực.
    - Nút **Stop / Cancel** gửi `cancel_token` tới PostgreSQL để dừng câu lệnh chạy lâu.
    - Hỗ trợ giới hạn số dòng hiển thị (Limit) để tránh tràn RAM khi `SELECT *` bảng lớn.
15. **Data Output Grid:**
    - Hiển thị bảng kết quả với tên cột, kiểu dữ liệu, biểu tượng khóa chính `[PK]`.
    - Phân biệt rõ giá trị `[null]`, số, chuỗi, boolean, timestamp, JSON.
    - Hỗ trợ cuộn ngang/dọc mượt mà với bảng nhiều cột, nhiều dòng.
    - Hiển thị tab `Messages` cho các câu lệnh DDL/DML (`INSERT`, `UPDATE`, `DELETE`, `CREATE TABLE`...) và thông báo lỗi chi tiết từ PostgreSQL.
16. **Xuất dữ liệu & Lịch sử:**
    - Copy giá trị ô / dòng ra Clipboard.
    - Export kết quả truy vấn ra file **CSV** hoặc **JSON**.
    - **Query History:** Lưu lại lịch sử các câu lệnh đã thực thi trong phiên/theo máy để click nạp lại vào Editor.

---

### Giai đoạn 2 — Mở rộng & Tối ưu Trải nghiệm (Sau khi hoàn thành MVP)
- **Quick View Table Data:** Click chuột phải vào Table → `View Top 100 Rows` hoặc `Count Rows`.
- **SQL Autocomplete cơ bản:** Gợi ý tên bảng và tên cột trong schema đang kết nối.
- **Tab Properties / SQL DDL:** Xem câu lệnh `CREATE TABLE` của bảng đang chọn trên Object Explorer.
- **Light / Dark Theme Switcher:** Giao diện Sáng (giống pgAdmin 4 mặc định trong ảnh) và Tối (hợp macOS Dark Mode).
- **Đóng gói `.app` bundle cho macOS M4** (`pgAdmin-RS.app`) để kéo thẳng vào `/Applications`.

---

## 5. Cấu trúc Thư mục Dự án Dự kiến

```text
pgadmin/
├── Cargo.toml
├── SPEC.md
└── src/
    ├── main.rs               # Entry point, cấu hình eframe/wgpu & font macOS
    ├── app.rs                # State tổng của ứng dụng & layout chính (Activity bar, Explorer, Tabs, Status bar)
    ├── models/
    │   ├── mod.rs
    │   ├── server.rs         # Struct ServerConfig, AuthMethod, SslConfig, SshConfig
    │   ├── db_tree.rs        # Cấu trúc cây Object Explorer (Server -> DB -> Schema -> Table -> Column)
    │   └── query.rs          # Struct QueryTab, QueryResult, QueryHistoryItem
    ├── services/
    │   ├── mod.rs
    │   ├── storage.rs        # Đọc/ghi config JSON & tích hợp macOS Keychain (keyring)
    │   ├── ssh_tunnel.rs     # Quản lý SSH Tunnel bằng russh (password & key file)
    │   └── pg_client.rs      # Kết nối tokio-postgres, introspect DB/Schema/Table, chạy query & cancel
    └── ui/
        ├── mod.rs
        ├── theme.rs          # Màu sắc, style mô phỏng pgAdmin 4 (Light/Dark)
        ├── activity_bar.rs   # Thanh icon dọc bên trái
        ├── object_explorer.rs# Cây thư mục bên trái + context menu + filter
        ├── server_modal.rs   # Modal Add/Edit Server (General, Connection, SSH Tunnel, Advanced)
        ├── dashboard.rs      # Màn hình Welcome / Quick Links / Server Info
        ├── query_tool.rs     # SQL Editor, Toolbar, Query History
        └── data_grid.rs      # Bảng Data Output, Messages, Export CSV/JSON
```

---

## 6. Lộ trình Thực hiện

1. **Bước 1 — Khởi tạo Project & Skeleton UI:** Tạo `Cargo.toml`, cấu trúc thư mục, dựng layout chính (`eframe`/`egui`) giống pgAdmin 4 (Activity Bar, Object Explorer, Tabbed Workspace, Status Bar).
2. **Bước 2 — Quản lý Server & Keychain:** Xây dựng `ServerConfig`, lưu/đọc file JSON + `keyring` (macOS Keychain), và hoàn thiện `server_modal.rs` (đủ các tab General, Connection, SSH Tunnel, Advanced).
3. **Bước 3 — Backend PostgreSQL & SSH Tunnel:** Cài đặt `russh` port forwarding + `tokio-postgres` kết nối trực tiếp hoặc qua tunnel + nút `Test Connection`.
4. **Bước 4 — Object Explorer:** Load danh sách Databases → Schemas → Tables → Columns/Indexes bất đồng bộ và hiển thị lên cây thư mục kèm context menu.
5. **Bước 5 — Query Tool & Data Output:** Xây dựng SQL Editor (syntax highlight, `Cmd+Enter`, `Cancel`, `Query History`) và bảng `Data Output` (virtualized table, `[null]`, kiểu dữ liệu, Export CSV/JSON).
6. **Bước 6 — Kiểm thử & Đóng gói `.app`:** Test thực tế với PostgreSQL local & qua SSH Tunnel trên macOS M4, tối ưu hiệu năng và đóng gói thành `pgAdmin-RS.app`.
