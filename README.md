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

### 主題編輯器

1. 在「桌面外觀」選好主題，再切到「主題編輯器」。也可按「新增主題」，從目前的基底開始，或按「開啟主題檔…」編輯現有的 WinBind JSON。
2. 輸入主題名稱，選擇基底主題，調整 Windows 與應用程式模式、強調色及桌布。預覽會隨設定更新。切換基底時，與原基底預設相同的配色及模式會使用新基底的預設值。
3. 按「儲存」更新已開啟的檔案。首次儲存或按「另存新檔…」時可選擇檔名及位置。預設存到 `%LOCALAPPDATA%\WinBind\CustomThemes`。主題名稱會顯示在主題清單及預覽中，可以和檔名不同。
4. 按「套用至 Windows」即可套用目前的預覽。若要切換主題或關閉程式，WinBind 會提示處理未儲存的變更。

儲存新主題或另存使用圖片桌布的主題時，WinBind 會將圖片複製到 JSON 旁的 `wallpaper-…` 資料夾。分享或搬移時請連同這個資料夾一起帶走。

### JSON 主題格式

也可複製 [森林主題範例](examples/themes/forest.json) 並用文字編輯器修改。將 UTF-8 編碼的 `.json` 存到「桌面外觀」的「自訂主題 → 開啟資料夾」所指的位置，再按「重新整理」更新清單。JSON 放在資料夾的最上層，也可以用「開啟主題檔…」直接載入其他位置的檔案。在文字編輯器修改已載入的檔案後，重新選取該主題即可讀入修改。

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

## 工作列 Dock 模式

1. 在「工作列」勾選「啟用 Dock 模式」。Dock 會在主螢幕底部保留空間，最大化視窗會避開該區域。手動移到該區域的視窗可蓋過 Dock，方便點擊。其他程式進入全螢幕時，Dock 會隱藏。
2. 用「釘選執行檔…」加入常用程式。Dock 會將同一應用程式的視窗合成一個圖示，圖示下方的亮點代表程式開著。點擊可啟動、切換或最小化視窗，按右鍵可挑選個別視窗。項目超出寬度時可用左右箭頭或滾輪瀏覽。
3. 可以另行勾選「自動隱藏 Windows 工作列」。將游標移到工作列所在的螢幕邊緣即可叫回原生工作列。自動隱藏是 Windows 系統設定，關閉 Dock 後仍會生效，可在同一頁取消勾選。

WinBind 關閉時會移除 Dock。模式及釘選順序儲存在 `%LOCALAPPDATA%\WinBind\dock.json`，下次開啟 WinBind 時會套用。

## 工作區快照

1. 排好要保留的視窗，切到「工作區」並按「擷取目前視窗」。勾選要納入的視窗，輸入名稱並按「儲存快照」。快照會記住位置、大小、螢幕和最大化或最小化狀態，並存到 `%LOCALAPPDATA%\WinBind\Workspaces`。
2. 選擇快照，再按「預覽還原」。同一程式有多個可能的視窗時，可依視窗標題和目前位置手動選取。原螢幕無法辨識時，預覽會標出改用主螢幕的視窗。
3. 按「還原」後，作業結果會列出已還原的視窗及任何調整或略過的原因。若螢幕或 Windows 工作區在套用前變更，WinBind 會更新預覽讓你重新確認。
4. 按「撤銷上次還原」可回到最近一次還原變更前的位置。套用後自行移動或關閉的視窗會略過。快照可在下次啟動 WinBind 後使用，撤銷紀錄保留在目前執行階段。

## 驗證

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

在 Windows 桌面環境執行 `cargo test native_placement_round_trip -- --ignored`，會用暫時測試視窗和 Dock 驗證三種視窗狀態的跨螢幕還原、工作區變更、快照與撤銷流程。
