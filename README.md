# WinBind

WinBind 是以 Rust 製作的 Windows 外觀工作室。以本機 WindowBlinds 的主題庫、即時預覽和配色調整為功能參考，採用獨立設計的介面與桌布。

## 執行

在 Windows 上安裝 Rust stable 的 MSVC 工具鏈，以及含 C++ 桌面開發工作負載的 Visual Studio Build Tools。

```powershell
cargo run
cargo build --release
```

正式版位於 `target\release\winbind.exe`。繁體中文介面使用本機 Windows 中文字型。

## 使用

1. 從「內建主題」選擇白金、極夜、潮汐、珊瑚或晨霧。白金預設使用灰紫色菱格桌布、靛紫強調色與淺色模式。
2. 在「調整外觀」分別設定 Windows 和應用程式的深淺色及強調色。桌布可調整內建圖案的主色、使用自訂純色，或選擇自己的圖片。切換桌布類型時會保留已選的圖片和各自的顏色，桌面預覽會跟著更新。
3. 按「套用至 Windows」。WinBind 將主題和桌布一起存到 `%LOCALAPPDATA%\WinBind\Themes`，再交給 Windows 開啟。套用後可在「設定 → 個人化 → 佈景主題」切換回其他主題。
4. 「開啟 Windows 主題」可讓 Windows 開啟現有的 `.theme`、`.themepack` 或 `.deskthemepack`。

內建主題使用 Windows 的 Aero 視覺樣式。深淺色和強調色的顯示範圍取決於 Windows 版本與應用程式。

Windows 原生格式與開啟方式見 [Microsoft 的 Theme File Format](https://learn.microsoft.com/en-us/windows/win32/controls/themesfileformat-overview)。

### 製作自訂主題

在「桌面外觀」的「自訂主題」區，可用兩種方式製作主題：

- 在介面調好配色與桌布，按「儲存目前主題…」。預設存到 `%LOCALAPPDATA%\WinBind\CustomThemes`，並以檔名作為主題名稱。使用圖片桌布時，WinBind 會在 JSON 旁新增 `wallpaper-…` 資料夾並複製圖片。分享或搬移時請一起帶走。
- 複製 [森林主題範例](examples/themes/forest.json) 並用文字編輯器修改。將 UTF-8 編碼的 `.json` 存到「開啟資料夾」所指的位置，再按「重新整理」更新清單。JSON 放在資料夾的最上層，也可以用「開啟主題檔…」直接載入其他位置的檔案。

從清單選擇主題後，即可預覽、繼續調整或「套用至 Windows」。在文字編輯器修改已載入的檔案後，重新選取該主題即可讀入修改。

| 欄位 | 可用值 |
| --- | --- |
| `name` | 必填的主題名稱 |
| `base` | `platinum`（預設）、`midnight`、`tide`、`coral`、`mist` |
| `accent` | RGB 陣列，例如 `[143, 205, 136]`，每個數值為 0–255。省略時沿用基底主題 |
| `apps`、`system` | 各自設定為 `light` 或 `dark`。省略時沿用基底主題 |
| `position` | `fill`（預設）、`fit`、`stretch`、`center` |
| `wallpaper` | 省略時使用基底主題的圖案。也可指定下列物件 |

```json
{ "mode": "pattern", "color": [14, 57, 39] }
```

```json
{ "mode": "solid", "color": [14, 57, 39] }
```

```json
{ "mode": "picture", "path": "images/forest.jpg" }
```

內建圖案的 `color` 可省略。圖片支援 PNG、JPEG 和 BMP。相對路徑以 JSON 檔案的位置為準，Windows 絕對路徑可寫成 `C:/Pictures/forest.jpg`。

## 應用程式換膚

1. 「應用程式換膚」預設開啟「全域白金外觀」。相容的標準視窗會使用白金色標題列、靛紫按鈕反饋及白底深色文字清單。按鈕保留 Windows 的操作位置。自行繪製標題列的程式需要有可辨識的原生按鈕和單色底，才能以相同底色套用復古按鈕。
2. 從開啟中的視窗新增規則，或選擇應用程式的 `.exe`。可選擇相容控制項的皮膚，或將該應用程式設為「排除」。規則依執行檔完整路徑比對，並儲存在 `%LOCALAPPDATA%\WinBind\app-skins.json`。
3. 取消勾選「全域白金外觀」即可改回依規則換膚。取消勾選「啟用換膚」會還原所有程式。高對比模式下會暫停應用程式換膚。

視窗框架配色使用 Windows 11 Build 22000 起提供的 DWM 顏色屬性。實際效果取決於目標視窗是否使用相容的標準框架。Windows 10 和 11 的相容標準清單可使用 WinBind 的清單配色。WinBind 執行期間會更新已開啟與新出現的視窗，正常退出時會還原已變更的框架與清單。[Microsoft DWM 屬性文件](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute)

### Notepad++ 控制項

1. `cargo build --release` 也會產生 `target\release\winbind_skin.dll`。DLL 的架構須與 Notepad++ 相同。
2. 將 DLL 放在 Notepad++ 安裝或可攜版目錄下的 `plugins\winbind_skin\winbind_skin.dll`，再重新啟動 Notepad++。
3. 為該執行檔選擇「框架與相容控制項」，接著開啟 Notepad++ 的尋找對話框，即可查看按鈕換膚結果。外掛會依已儲存的規則更新按鈕，WinBind 關閉後仍會使用該規則。

目前在 Windows 10 x64 驗證了 Notepad++ 的標準文件清單與尋找按鈕，以及 7-Zip 的標準檔案清單。Windows 11 框架效果有待實機驗證。WindowBlinds 的 `.wba`／`.uis` 匯入尚未實作。[Notepad++ 外掛文件](https://npp-user-manual.org/docs/plugins/)

## 驗證

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```
