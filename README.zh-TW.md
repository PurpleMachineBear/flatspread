# Flatspread 展平

[English](README.md)

把書攤在 CZUR 高拍儀下，一頁一頁翻過去，就得到一份平整、乾淨、可以搜尋的 PDF。

全部在自己的電腦上完成：不用帳號，不上雲端，也不連網路。

Flatspread 是獨立專案，並非由 CZUR 製作、認可或提供支援。CZUR 的名稱與商標屬於其所有人。

![帶有雷射線的彎曲書本，以及拉平後的兩頁](docs/images/flattening.jpg)

*圖中是 `demo` 資料夾裡由電腦合成的書，經 Flatspread 處理。*

## 與原廠軟體比較

原廠的 CZUR Scanner 同樣用雷射拉平、同樣能翻頁自動拍。以下數字都來自同一台 Mac（M4 Pro），量法和不足之處寫在表格下方的註解。CZUR 另有較新的 Image+，這裡沒有測量：

| | Flatspread | 原廠 CZUR Scanner 5.5.5 |
|---|---|---|
| 原廠拉平過的頁面，文字行還歪多少（每 100 mm） | 接手處理後剩 **0.02 mm** | 0.43 mm ¹ |
| 處理一張跨頁照片 | **約 0.1 秒** | 約 2.1 秒 ² |
| App 大小 | **86 MB**，含文字辨識模型 | 2.6 GB |
| 關掉 App 以後 | **不留任何程式** | 背景程式以 root 身分繼續執行 ³ |
| 原始碼 | **公開**，MIT 授權 | 不公開 |

- **更平**：雷射只量得到三條線，線與線之間的紙面只能推算，所以拉平後字行還會微彎。Flatspread 多做一步，用整頁的文字行把剩下的彎曲一次解掉。
- **更快**：影像處理從頭寫起，一張照片由所有核心同時解碼，並用上向量指令。翻頁的速度就是掃描的速度。
- **更小**：沒有內嵌瀏覽器，也沒有大型函式庫。86 MB 裡大部分是文字辨識模型。
- **不占用掃描器**：中斷連線就完全放手，不在系統裡留下任何東西。

其他值得一提的：

- **不挑桌面**：淺色、木紋、彩色桌面都能找到書頁，深色封面也行。
- **手指與反光**：頁緣的手指會去掉。可能蓋到字或被燈光反光蓋掉的頁面會標出來，按 R 重拍，被遮住的部分就從第二張照片補回來。拍糊的會自己重拍。
- **漏頁提醒**：印刷頁碼跳號時，會說出缺哪幾頁，書歸位之前就能發現，並直接補拍插入到那個位置。這要靠文字辨識；在 Linux 上，匯出過可搜尋的 PDF 才會知道。
- **乾淨但不漂白**：鉛筆字、淺色格線和淡色塊會留下，紙張背面透過來的字會去掉。選「黑白」時，圖片會用網點保留深淺，像報紙印刷那樣。
- **匯出**：整本或只匯出選取的頁面，可選完整畫質 PDF、小檔案 PDF（約 150 dpi），或每頁一張 JPEG。PDF 尺寸與原書相同，中文、英文、日文都能搜尋，在本機辨識，每秒約三頁。
- **整理頁面**：點選或用滑鼠框選照片，就能一起移除、換位置或改色彩。只有一頁不要匯出時，按那一頁上的按鈕。每一步都能還原，移除的頁面隨時可以放回去。全程可以只用鍵盤，也支援螢幕報讀軟體。
- **對照原圖**：頁面可以和原來的照片並排；放大後，兩邊顯示同一個位置，並且一起移動。
- **不會弄丟**：原始照片從不修改，書就是一般資料夾，改了設定可以整本重做，不必重掃。磁碟滿了，新照片會先留在記憶體，有空間就自動存檔。
- **不占資源**：開著 300 頁的書、沒事做的時候，連視窗在內約用 180 MB 記憶體，不占處理器。
- **沒有掃描器也能用**：把照片拖進視窗就好，支援 JPEG，或系統看得懂的其他格式，例如 PNG，在 Mac 上還有 HEIC。有掃描器時，即時畫面還可以拿來投影，能旋轉、放大、凍結與畫線。

介面有 English、繁體中文、简体中文。

### 原廠比較強的地方

輸出 Word、Excel、TXT，辨識公式與條碼，浮水印、TIFF、列印、投影錄影和雲端，Flatspread 都沒有。Flatspread 也只在 ET26 Pro（ET Max）上試過。需要這些功能或使用其他機型，請用原廠軟體。兩者可以同時安裝，但一次只能有一個連接掃描器。

<sub>¹ 取原廠軟體自己拉平過的書頁成品，量文字行偏離水平直線的幅度，再把同一頁交給 Flatspread 處理後重量。198 頁中有 167 頁的文字夠多、可以量測，167 頁全部變好。這代表原廠成品裡還留著 Flatspread 去得掉的彎曲；從同一張原始照片各做一次的比較還沒做。<br>
² 原廠的數字是它自己紀錄檔裡 121 次拍攝的中位數，Flatspread 是 286 張實拍照片的平均（0.12 秒），兩者量法不完全相同。<br>
³ 2026 年 12 月在我們的 Mac 上觀察到的情形。其中一個程式會一直占用掃描器，其他軟體因此連不上。</sub>

![主視窗](docs/images/window.zh-TW.jpg)

## 目前狀態

| | |
|---|---|
| CZUR ET26 Pro（也以 ET Max 的名稱販售）+ macOS（Apple 晶片） | 可用，已實際拍攝超過 250 次跨頁 |
| 視窗裡的亮度鈕 | 有效，已用實拍照片確認。紙張反光時可調暗，照片偏暗時可調亮 |
| 機身上的 + − 鍵 | 沒有作用。按下時沒看到掃描器送出任何訊號。原廠對類似機型的說明是：接 HDMI 螢幕時用來縮放畫面 |
| 淺色、木紋、彩色桌面 | 白書放在白床單上已實際掃描過，其他顏色是用電腦合成的照片測試 |
| Linux | 在 Ubuntu 24.04（Intel 與 ARM）上可以編譯並通過 Rust 測試。還沒試過實體掃描器；使用 ONNX Runtime 的文字辨識只在 macOS 上試過 |
| 其他 CZUR 機型 | 不確定。USB 編號為 `04fc:6333` 的可能可用，歡迎回報 |

### 目前做不到的

- 戴白手套時，頁緣會留下痕跡。
- 畫面裡只有空桌面時，可能會被當成一頁。
- 印刷的底色若是緩慢漸層，可能被當成光線不均，變成白色或均勻的顏色。
- 完全沒有文字的頁面，沒辦法用字行校正，會留下約 0.1 到 0.3 公釐的彎曲。
- 排得很緊的英文，可搜尋文字裡的單字可能黏在一起。實際的書每 500 個字不到 1 個，示範照片的小字則多得多。
- 手機拍的照片沒有雷射線，只能靠頁面邊緣和文字行拉平，準確度較低。

如果有頁面處理得不好，請開 issue 並附上 `raw` 資料夾裡的原始照片，這是最有用的回報。請留意，照片會公開，請只上傳您有權公開的頁面。

## 在 macOS 安裝

需要 macOS 12.3 以上（文字辨識需要 13 以上）與 Apple 晶片。目前還沒有現成的 App 可下載，請自行建置，約一分鐘，需要先裝 [Homebrew](https://brew.sh)：

```sh
git clone https://github.com/PurpleMachineBear/flatspread
cd flatspread
brew install rust jpeg-turbo libusb
tools/models.sh   # 文字辨識，可省略：下載 170 MB 的模型並轉成 Mac 用的格式
./build.sh        # 產生 build/Flatspread.app
open build/Flatspread.app
```

### 為什麼要輸入管理員密碼

連接掃描器時，macOS 會跳出視窗要求管理員密碼。原因是：

- 掃描器在 macOS 眼中是一台攝影機，一插上就由系統的攝影機驅動程式接管。但雷射影像、校準資料和拍照鍵，都要用掃描器自己的 USB 指令才拿得到，系統的相機功能不提供。
- 要從系統驅動程式手中接過這種裝置，macOS 只允許 root，或 Apple 個別核准的開發者。

原廠軟體也需要 root。它在安裝時要一次密碼，之後把背景程式留在系統裡。Flatspread 選擇不留東西，所以每次連接都會問：

- Flatspread 本身以一般使用者身分執行。只有一個 USB 小程式用 root，它只接受拍照、調亮度和結束三種指令，中斷連線就結束。
- 密碼輸入在 macOS 自己的視窗裡，Flatspread 看不到。
- 不安裝任何系統元件。如果裝有原廠軟體，連接時會停止它占用掃描器的背景程式，但不會移除任何檔案。
- 程式碼在 `src/bin/flatspread-usb.rs`、`src/device` 與 `src/os.rs`，可以自己檢查。

只匯入照片時不需要密碼。Linux 設定一次 USB 規則後也不需要。

## 在 Linux 安裝

需要 Rust 1.89 以上。

```sh
git clone https://github.com/PurpleMachineBear/flatspread
cd flatspread
sudo apt install build-essential libturbojpeg0-dev libusb-1.0-0-dev
tools/models.sh   # 文字辨識，可省略；見下方說明
./build.sh        # 產生 build/flatspread
sudo cp linux/70-czur.rules /etc/udev/rules.d/   # 不用 root 就能使用掃描器
```

完成後重新插上掃描器，執行 `build/flatspread`。有 Chromium 系瀏覽器時會開成獨立視窗，關閉視窗即結束程式；否則使用預設瀏覽器，需在終端機按 Ctrl-C 結束。

匯出時要選其他資料夾，需要 `zenity` 或 `kdialog`；Ubuntu 桌面版已內建前者。

文字辨識另外需要 [ONNX Runtime](https://github.com/microsoft/onnxruntime/releases)，或在 Intel 顯示晶片上使用 [OpenVINO](https://docs.openvino.ai)。如果發行版沒有提供或檔名不同，請指定程式庫的位置：`FLATSPREAD_ONNXRUNTIME=/path/to/libonnxruntime.so build/flatspread` 或 `FLATSPREAD_OPENVINO=/path/to/libopenvino_c.so build/flatspread`

## 使用

1. 把書攤開放在掃描器下，四個角都要入鏡。桌面的顏色或亮度要和紙有差別，深色最好。
2. 連接掃描器。拍第一張時會自動建立書本。
3. 按空白鍵拍攝，或讓它在翻頁後自動拍攝。聽到「嗒」一聲就可以翻頁，兩聲低音表示這頁要再看一下。
4. 看過標示建議重拍的頁面，再匯出。

書本存放在 `~/Flatspread`：`raw` 是原始照片，從不修改；`pages` 是成品。PDF 在 `~/Flatspread/exports`，匯出時也可以改選別的資料夾；那裡原有的檔案絕不會被蓋掉。

沒有掃描器也想試試：Linux 執行 `build/flatspread -simulate demo`，macOS 執行 `build/Flatspread.app/Contents/MacOS/Flatspread -simulate demo`。

| 選項 | |
|---|---|
| `-library 資料夾` | 把書本放在別的資料夾 |
| `-simulate 資料夾` | 播放 JPEG 檔，代替掃描器 |
| `-no-window` | 只印出網址，不開視窗 |

## 開發

`cargo test --release` 會執行全部測試，不需要掃描器。`JOBS=4 node tests/ui.mjs target/release/flatspread demo` 會在 Chrome 裡把整個介面操作一遍（需要 Node 22 以上，不用裝套件），`node tests/window.mjs target/release/flatspread demo` 在 Mac 版自己的視窗裡試選單、滾輪和觸控板，`node tests/walk.mjs target/release/flatspread demo` 則在介面裡隨機操作。頁面不會遺失或弄混這件事，另外以窮舉方式檢查：在電腦跑得完的範圍內，每一種先後順序都走過一遍，見[哪些有證明、哪些只是抽樣](docs/verification.md)（英文）。凡是更動書本、檔案、執行緒或復原的修改，都要附上這種檢查。另見[運作原理](docs/design.md)與[掃描器通訊方式](docs/device-notes.md)（英文）。

[MIT 授權](LICENSE)，[第三方元件](THIRD-PARTY.md)
