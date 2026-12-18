<div align="center">
  <img src="extension/icons/icon128.png" alt="Genshin-Helper アイコン" width="92" height="92" />
  <h1>Genshin-Helper</h1>
  <p><strong>HoYoLAB・AppSample・Kongying Tavern 対応 — 100%受動型コンピュータビジョン マップ同期・60fps ライブレーダー・360° ナビゲーションオーバーレイ</strong></p>
  <p>
    <a href="README.md">English</a> | <a href="README.vi.md">Tiếng Việt</a> | <strong>日本語</strong> | <a href="README.ru.md">Русский</a>
  </p>
  <p>
    <a href="https://github.com/tuanminh26596/Genshin-helper/releases"><img src="https://img.shields.io/badge/release-v5.10.3-38bdf8?style=flat-square" alt="リリース v5.10.3"></a>
    <a href="https://github.com/tuanminh26596/Genshin-helper/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tuanminh26596/Genshin-helper/ci.yml?branch=main&label=CI&style=flat-square" alt="CI"></a>
    <img src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0ea5e9?style=flat-square" alt="Windows 10/11 x64">
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-22c55e?style=flat-square" alt="MIT License"></a>
    <a href="https://discord.gg/DdA4qyvqH3"><img src="https://img.shields.io/badge/Discord-%E3%82%B3%E3%83%9F%E3%83%A5%E3%83%8B%E3%83%86%E3%82%A3-5865F2?style=flat-square&logo=discord&logoColor=white" alt="Discord コミュニティ"></a>
    <a href="https://ko-fi.com/minmories"><img src="https://img.shields.io/badge/Ko--fi-minmories-FF5E5B?style=flat-square&logo=kofi&logoColor=white" alt="Ko-fi"></a>
  </p>
  <p>
    <img src="docs/media/demo-v57-en.gif" alt="Genshin-Helper v5.10.3 デモ: 60Hz Webマップ同期、Mマップルート重ね合わせ、ライブレーダー＆ガイドカード、スマホLANコンパニオン、100%受動CVの実証" width="800" />
    <br/>
    <sub><em>60 Hz Webマップ同期 · Mマップ ルート重畳表示 · ライブレーダー＆ガイドカード · スマホ LANコンパニオン · CPU約2% 100%受動CV</em></sub>
  </p>
  <p>
    <a href="https://github.com/tuanminh26596/Genshin-helper/releases/latest"><strong>⬇ セットアップ v5.10.3 をダウンロード (~8.9 MB)</strong></a>
    &nbsp;·&nbsp;
    <a href="https://tuanminh26596.github.io/Genshin-helper/?lang=ja"><strong>📖 図解ガイドブック</strong></a>
    &nbsp;·&nbsp;
    <a href="#supported-interactive-maps">対応マップ</a>
    &nbsp;·&nbsp;
    <a href="#quick-start">導入手順</a>
    &nbsp;·&nbsp;
    <a href="#hotkeys">ショートカットキー</a>
    &nbsp;·&nbsp;
    <a href="#quick-troubleshooting">トラブルシューティング</a>
    &nbsp;·&nbsp;
    <a href="https://discord.gg/DdA4qyvqH3">Discord サポート</a>
    &nbsp;·&nbsp;
    <a href="#support-the-project">☕ 開発支援</a>
  </p>
</div>

---

<a id="supported-interactive-maps"></a>

## 対応インタラクティブマップ

**Genshin-Helper** は **3つの主要コミュニティマップすべて** でそのまま動作し、さらに **拡張機能ポップアップ → Tab 2（ツール）** 内に **1クリック元に戻す（Undo）対応の6方向マップ間進捗同期ツール** (`HoYoLAB ↔ AppSample ↔ Kongying`) を内蔵しています：

| インタラクティブマップ | 60Hz同期＆レーダー | 内蔵ルート連携 | 標記＆攻略ガイド (`Alt+F` / `Alt+H` / `Alt+N`) | 6方向進捗インポート |
| --- | :---: | :---: | :---: | :---: |
| [**HoYoLAB テイワットマップ**](https://act.hoyolab.com/ys/app/interactive-map/index.html#/map/2) | ✅ 完全対応 | ✅ 完全対応 | ✅ 公式＋コミュニティ投稿 | ✅ 同期元＆同期先 |
| [**AppSample Genshin Map**](https://genshin-impact-map.appsample.com/#/) | ✅ 完全対応 | ✅ 内蔵ルート対応 | ✅ 自動同期＋コメント | ✅ 同期元＆同期先 |
| [**Kongying Tavern v3**](https://v3.yuanshen.site/#/) *(yuanshen.site)* | ✅ 完全対応 | ➖ Webマップ経由 | ✅ 自動同期＋攻略画像 | ✅ 同期元＆同期先 |

---

## 主な特徴 (`v5.10.3`)

**Genshin-Helper** は、**原神 (Windows 10/11 64-bit)** 向けのローカル完結・**100%受動型コンピュータビジョン (CV)** コンパニオンです。Pure Rust 製（外部DLL `0` 個、CPU負荷約 `2%`、待機時 `0%`）で画面ピクセルのみを参照し、ゲームメモリの読み書き、DLLインジェクション、偽装キー送信 (`SendInput`) を一切行いません。

- **マルチマップ即時同期・完全 `VI / EN / JA / RU` 対応・手動階層ロック:** HoYoLAB・AppSample・Kongying Tavern 間で 60Hz 同期。UI・攻略・トレイ・ピン名まで4言語（日/越/英/露）対応（HoYoLAB Webが他言語のままでも自動切替）し、4隅ターゲット枠や **`Shift + 右クリック`** で現在地/地下階層 (`B1/B2`) を手動ロックできます。
- **フローティング ライブレーダー (60fps, ``Alt + ` ``) & Mマップ ルート重畳表示:** レーダーは既定 OFF（CPU/RAM消費 `0%`）で、公式ピンアイコン・高視認性階層バッジ (`▲`/`▼`/`↕`)・360°カメラ視界コーン・フィルター同期・色分けルート線に対応。ゲーム内全体マップ (`M`) にも回収ルートを直接描画します。
- **ルートセンター・Webマップ区間ドロワー・寄り道 (`Alt + V` / `Alt + F7`)・Paimon.moe 取込:** EN/JA略称・全角IME対応検索、Webマップ全体俯瞰＋固定区間ドロワー（マップ上で区間ON/OFF・選択書き出し・区間/全体リセット）、案内ポイント分離（`Alt + F` でローカル通過、収集対象のみ番号表示＆`Alt + E` 周回）、寄り道 (`Alt + V`)、即時終了 (`Alt + F7`)、Paimon.moe 1タップ取込を搭載。
- **録画対応ミニHUD & ルート自動ガイド (`Alt + H` / `Alt + N`):** 透過360°ミニHUDと攻略カード（BetterGI/配布ルートにも HoYoLAB＋AppSample から2段階自動マッチし、案内ポイント上では次の収集対象を先読み、`Alt + N` で別ヒント切替）。OBS/NVIDIA `Alt + F9` 映し込み切替対応。
- **コントローラー対応 (Xbox・PlayStation・Switch):** 読み取り専用の `XInput 1.4` + Overlapped HID（`DualSense`・`DualShock 4`・`Switch Pro`・`SDL_GameControllerDB`) でゲームパッド時の縮小ミニマップ (`~0.835×`) を自動検出し、**ポップアップ → Tab 4 → コントローラー** で同時押し設定も可能です。
- **Windows HDR 自動対応 & 60Hz 多層トラッキング:** HDRディスプレイ (`IDXGIOutput6` + 16bit WGC トーンマッピング、SDR環境は GDI `SRCCOPY`) を自動判別し、SIFT＋Wiener位相相関＋0.5倍構造的階層判定・地下ワープ後再特定・オフライン RootSIFT 全テイワット位置特定を組み合わせます。
- **モバイル LAN コンパニオン (`:8766`)・署名済み Firefox `.xpi`・検証済みアップデーター:** 同じWi-Fi内のスマホでQRを読み取れば1:1リアルタイムマップ＋ワンタップ標記が可能。Mozilla署名済み `.xpi`、FIPS 180-4 `SHA256SUMS.txt`＋GitHubビルド来歴証明、UACなし昇格タスク (`GenshinHelper_Elevated`) を備えています。

| ゲーム内ミニHUD・ガイドカード・ライブレーダー | 100%受動型CVの実証 (CPU約2% · RAM 181MB) |
| :---: | :---: |
| <img src="docs/media/v57-radar-guide-en.jpg" alt="ゲーム内ミニHUD・ガイドカード・ルート付きライブレーダー" width="100%" /><br/><sub>360°ミニHUD・ガイドカード (<code>Alt + H</code>)・ライブレーダー上の色分けルート</sub> | <img src="docs/media/v57-cv-proof-en.jpg" alt="CPU約2%・RAM 181MBおよび録画動画再生でも動作する100%受動CVの証明" width="100%" /><br/><sub>ゲームメモリへ一切アクセスせず、録画動画の再生画面上でもそのまま追跡可能</sub> |

<details>
<summary><strong>📸 追加スクリーンショット: Mマップ ルート重畳表示・スマホ LANコンパニオン・拡張機能コントロールセンター</strong></summary>
<br/>

| 全体マップ (`M`) 上へのルート直接表示 | スマホ LAN コンパニオン (ルート＋攻略カード) |
| :---: | :---: |
| <img src="docs/media/v57-mmap-route-en.jpg" alt="ゲーム内全体マップMの上に重ねて表示される回収ルート" width="100%" /><br/><sub>ゲーム内マップ (<code>M</code>) に回収ルートと最寄りワープポイントを直接表示</sub> | <img src="docs/media/v57-lan-mobile-en.jpg" alt="同期済みルートマップと攻略シートを表示するスマホLANコンパニオン" width="100%" /><br/><sub>同じWi-Fi内のスマホ/タブレットでQRを読み取り、等倍リアルタイムマップ＆標記</sub> |

<p align="center">
  <img src="docs/media/extension-popup.jpg" alt="整理されたHoYoLABマップ上の拡張機能コントロールセンター" width="88%" />
  <br/>
  <sub><em>すっきりしたインタラクティブマップ上で動作する MV3 拡張機能コントロールセンター</em></sub>
</p>
</details>

---

<a id="quick-start"></a>

## クイックスタート

> 📖 **初めての方・他マップから移行したい方へ:** 視覚的な解説や操作例が見られる **[図解 Web ガイドブック](https://tuanminh26596.github.io/Genshin-helper/?lang=ja)** をご用意しています（コントロール画面・ライブレーダー・Mマップルート・地下階層・6方向マップ間同期・コントローラー・LANコンパニオン対応）。

1. **デスクトップアプリをインストール:** [**GitHub Releases**](https://github.com/tuanminh26596/Genshin-helper/releases/latest) から **`GenshinHelper-Setup-v5.10.3.exe`** (`~9.0 MB`・外部DLL `0`) をダウンロードし、**管理者として実行**してください *(Windows UIPIの制約上、原神の上でホットキーやHUDを動作させるために必要です)*。`GenshinHelper.exe` にはメインウィンドウがなく、**Windows タスクトレイ**（時計横の `^`）で静かに常駐し、初回起動時に公開HoYoLABマップメタデータ (~15 MB) を1回だけ自動取得します (約10〜20秒)。
2. **ブラウザ拡張機能を導入 (初回のみ):** インストール完了時に **拡張機能セットアップガイド** (`install_extension.html`) が自動で開きます *(いつでも **スタートメニュー → Genshin Helper → ブラウザ拡張機能セットアップガイド** から開けます)*。
   - **Chrome / Microsoft Edge / Brave:** `chrome://extensions`（または `edge://extensions` / `brave://extensions`）を開く → **デベロッパーモード**をON → **パッケージ化されていない拡張機能を読み込む** → インストール先内の **`extension` フォルダ自体**（既定 `C:\Program Files\Genshin Helper\extension`、中の `manifest.json` ではなくフォルダを選択）を選ぶ → コンパスアイコンをツールバーに固定します。
   - **Firefox (140+):** [**GitHub Releases**](https://github.com/tuanminh26596/Genshin-helper/releases/latest) から Mozilla 署名済みの **`GenshinHelper-Firefox-v5.10.3.xpi`** をダウンロードし、Firefox へドラッグ＆ドロップしてください（または `about:addons` → 歯車アイコン → *ファイルからアドオンをインストール...*）。インストーラーが Native Messaging を事前登録するため電源連携が自動動作します。
3. **対応マップを開いて緑の `ON` を確認:** [**HoYoLAB**](https://act.hoyolab.com/ys/app/interactive-map/index.html#/map/2)・[**AppSample**](https://genshin-impact-map.appsample.com/#/)・[**Kongying Tavern v3**](https://v3.yuanshen.site/#/) のいずれかを開き *(すでに開いている場合は `F5` 更新)*、ツールバーの拡張機能バッジが緑色の **`ON`** になることを確認します。
4. **ボーダレスウィンドウ設定＆ `M` キーで初回同期:** 原神の表示設定を **ボーダレス** *(または拡張機能ポップアップの **ボーダレス起動**)* に設定し、ゲーム内で **`M`** キーを1秒ほど開いて軽い通知音が鳴ったら閉じて探索スタートです！

> **旧バージョンからのアップデート方法:** 新しい Setup EXE をそのまま上書き実行したあと、`chrome://extensions` / `edge://extensions` で Genshin Helper の **再読み込み (↻)** を1回押すだけです（ホットキーや設定はすべて維持されます）。Firefox 版は新しい `.xpi` を上書き導入してください。

<details>
<summary><strong>🛠️ ソースからビルド (Rust 1.92+ / Edition 2024)・CLI フラグ・設定ファイル</strong></summary>
<br/>

前提環境: [Rustup (`msvc` stable)](https://rustup.rs/) および Visual Studio Build Tools (C++ ワークロード)。

```powershell
git clone https://github.com/tuanminh26596/Genshin-helper.git
cd Genshin-helper

Copy-Item config.example.json config.json
cargo build --manifest-path rust/Cargo.toml --release -p gh-app -p gh-host
# 任意の前処理取得 (初回起動時にも自動実行されます):
cargo run --manifest-path rust/Cargo.toml --release -p gh-app -- --sync-data
# 開発用 Native Messaging ホスト登録 (extension/ 用):
pwsh -NoProfile -ExecutionPolicy Bypass -File scripts/register_dev_native_host.ps1
```

`GenshinHelper.exe` を直接起動（UAC確認、スキップ時は `--no-elevate` または `GH_NO_ELEVATE=1`；Inno Setup 6 環境で `installer/build_release.ps1` を実行すると `dist/installer/GenshinHelper-Setup-v5.10.3.exe` を生成します）。

- **CLI フラグ:** `--sync-data`, `--no-tray`, `--standby`, `--minimized`, `--record-minimap <SECONDS>`, `--port <PORT>`, `--lan-port <LAN_PORT>`, `--config <PATH>`, `--no-mutex`, `--no-elevate`.
- **`hoyolab_sync` (`config.json`):** 起動時に HoYoLAB `map_version` を自動確認 (`"auto_check_on_startup": true`, `"auto_update_mode": "notify_only"` | `"auto_download"` | `"off"`).

</details>

---

<a id="hotkeys"></a>

## 既定のホットキー (`v5.10.3`)

Shift/Ctrl 不要・左手中心の `Alt` コンボ（**拡張機能ポップアップ → Tab 4 (ホットキー)** でキーボード＆コントローラーともに自由に変更可能）：

| 操作 | 既定キー | 用途 |
| --- | --- | --- |
| **ターゲット標記 / 取消** | `Alt + F` / `Alt + T` | HUD・ルート上のピンを即標記 (25m超は2回押し確認) / 直前の標記を取り消し。 |
| **ガイドカード / 別ヒント** | `Alt + H` / `Alt + N` | コミュニティ攻略画像カードの表示切替 / 次の画像・ヒントへ切り替え。 |
| **ターゲット固定 / 解除** | `Alt + E` / `Alt + F2` | 表示中ピンに誘導を固定（標記するまで維持）。再押下でカメラ正面→周囲のピンへ順番にロック移動（カメラ向きで狙い指定、1周重複なし）／ロック解除して最寄りピンへ復帰。 |
| **前 / 次のルート区間** | `Alt + F5` / `Alt + F6` | 進行中ルートの前の区間・次の区間へ即切り替え（端でループ）。 |
| **近くのピンへ寄り道 / ルート停止** | `Alt + V` / `Alt + F7` | ルート進捗を保ったまま周辺のルート外ピンへ一時誘導 / 進行中ルートを即座に終了・クリア。 |
| **ライブレーダー / ミニHUD** | ``Alt + ` `` / `Alt + X` | 60fps ライブレーダー表示切替 (既定OFF) / ミニHUDの表示/非表示。 |
| **HUD配置変更 / 画面切替** | `Alt + F3` / `Alt + Q` | ミニHUD＆レーダーのドラッグ移動・拡大縮小 / 原神 ↔ Webマップのフォーカス切替。 |
| **不具合報告 (`.zip`)** | `Alt + F12` | UIDぼかし済み診断 `.zip` を作成して Discord `#report-a-bug` へ送信。（マップ `M` を開くと位置と階層を自動同期します。） |

- **日本語 (JIS) キーボードをご利用の方へ:** MS-IME 等を使用中でもホットキー記録枠は物理キー（`[` / `]`・英数字等）をそのまま認識し、`変換`/`無変換`/`半角/全角` 等の IME 制御キー誤入力を無視します。既定の ``Alt + ` `` が日本語配列上で押しにくい場合や IME の `Alt+半角/全角` と干渉する場合は、**Tab 4 (ホットキー)** 内のアドバイザ確認のうえ押しやすいキー（例: `Alt + B` やマウスサイドボタン等）へ変更してください。
- **ゲーム内メニュー誤爆を自動防止:** `Alt + F2` / `Alt + F3` / `Alt + F5` / `Alt + F6` は原神のマルチ (`F2`)・祈願 (`F3`)・イベント (`F5`)・星々の幻境 (`F6`) と同じキーですが、ゲームが前面にある間はトリガーキーを自動抑制するため、メニューが開かずダッシュ (`Shift` 押下中) でもそのまま使えます。NVIDIA / AMD / Discord / Steam 等と競合する場合は警告と代替キーを提案し、アプリ更新後も自分のキー設定はそのまま残ります。
- **手動位置＆階層ロック:** Webマップ上の任意地点で **`Shift + 右クリック`**（またはツールバーの **位置設定**）すると位置と地下階層 (`B1/B2`) を即座に固定できます。
- **録画・配信Tips:** OBS / `Win+Shift+S` / 画面共有にHUDを映したい場合はポップアップの **配信・録画に映す** をONにしてください（Alt+Tab時は自動で隠れます）。NVIDIA `Alt + F9` 録画時は `Alt + Z` → 設定 → プライバシー管理 → デスクトップキャプチャも有効にしてください。

---

<a id="quick-troubleshooting"></a>

## よくある質問・トラブルシューティング

<details id="quick-troubleshooting-details">
<summary><strong>❓ セットアップ・拡張機能フォルダ・HUD未表示・地下階層・クラウドゲーミング</strong></summary>
<br/>

1. **「Chrome でどの拡張機能を読み込めばいいですか？」**
   Chrome ウェブストアから別途ダウンロードする必要はありません。インストーラーがすでに `C:\Program Files\Genshin Helper\extension` へ配置しています。`chrome://extensions` で **デベロッパーモード** ON → **パッケージ化されていない拡張機能を読み込む** → **`extension` フォルダ自体**（中のファイルではありません）を選択してください。パスは **スタートメニュー → Genshin Helper → ブラウザ拡張機能セットアップガイド** からいつでも確認できます。
2. **「GenshinHelper.exe を開いても画面が出ません！」**
   仕様によりメインウィンドウはありません。画面右下の **Windows タスクトレイ**（時計横の `^` 内にあるコンパスアイコン）を確認し、すべての操作はブラウザの **拡張機能ポップアップ** から行います。
3. **「原神の上にミニHUDやライブレーダーが表示されない」**
   - 原神の画面モードを **ボーダレス** に設定してください（排他フルスクリーンは Windows の透過オーバーレイを遮断します。ポップアップの **ボーダレス起動** も利用可能）。
   - **ライブレーダー** は既定で **OFF** です。``Alt + ` ``（またはポップアップのスイッチ）でONにし、`Alt + X` でミニHUDが非表示になっていないか確認してください。
   - `GenshinHelper.exe` が **管理者権限** で起動しているかご確認ください（Windows UIPI要件）。
4. **「地下階層や現在地がずれた」**
   ゲーム内で一度 **`M`** を約1秒開くか、Webマップ上で **`Shift + 右クリック`** して正確な位置と階層をロックしてください。
5. **「GeForce NOW や動画上でも使えますか？／不具合報告の方法」**
   はい — 画面ピクセルだけを読むため、ミニマップが明瞭に映っていれば **GeForce NOW**・配信・録画動画上でも動作します。不具合時は **`Alt + F12`**（またはポップアップの **不具合報告**）で UID ぼかし済み `.zip` を作成し、Discord の [#report-a-bug](https://discord.gg/FSG2untYs5) で非公開チケットを開いてお送りください。

</details>

---

## アンチチート安全性・プライバシー・透明性

- **100%受動設計 — 正直なリスク説明:** 作者自身が日常利用するために、**ゲームメモリの読み書きゼロ**・**DLLインジェクションゼロ**・**DirectXフックゼロ**・**`SendInput` ゼロ** で構築しています。ただし HoYoverse 非公式のサードパーティ製ツールであるため「BANリスク0%」を保証するものではありません — **ご自身の判断と責任においてご利用ください。**
- **ログイン不要・テレメトリーなし:** ユーザー操作によるマップ同期時以外に HoYoLAB/AppSample/Kongying のアカウントやCookieへ一切触れず、`127.0.0.1:8765` のローカル通信のみで動作します。診断用 `.zip` (`Alt + F12`) はUID領域を自動ぼかし・個人情報除去します。
- **オープンソースビルド＆SmartScreenについて:** 署名なしのオープンソースEXE（グローバルホットキー `WH_KEYBOARD_LL` 利用）のため、初回ダウンロード時に Windows SmartScreen 警告が出る場合があります。公式リリースには `SHA256SUMS.txt` および GitHub Build Provenance Attestation が付属しており、ソースから直接確認・ビルドすることも可能です。

<details>
<summary><strong>📋 互換性一覧・免責詳細・システム構成</strong></summary>
<br/>

| 設定 / 環境 | 対応状況 | 動作および推奨設定 |
| --- | --- | --- |
| **ボーダレス / ウィンドウ** | 完全対応 | ミニHUD・ライブレーダー・Mマップルート表示およびシングルモニタープレイに推奨。 |
| **排他フルスクリーン** *(OS仕様)* | 表示不可 | Windows DWM が透過HUDを遮断します。内蔵の **ボーダレス起動** (`-popupwindow -screen-fullscreen 0`) をご利用ください。 |
| **管理者権限 / UIPI** *(Windows仕様)* | 要一致 | インストーラーが UAC不要で起動できる `GenshinHelper_Elevated` タスクを作成します（アンインストール時に自動削除）。 |
| **Windows HDR / Auto-HDR** | 完全対応 *(WGC自動)* | DXGI (`IDXGIOutput6`) でHDRを自動検出し、16bit WGCトーンマッピングで処理。SDR時は GDI `SRCCOPY` にフォールバック。 |
| **アスペクト比 / DPI / 入力 / 回転** | 完全対応 | `16:9`, `16:10`, `21:9`, `4:3`, DPI `100%〜200%`, KB+M & ゲームパッド (XInput + HID), ミニマップ固定/カメラ追従に対応。 |

- **NVIDIA オーバーレイ再割当:** ポップアップで明示的に許可した場合のみ実行し、自動バックアップ＋1クリック復元に対応しています。
- **対象環境＆ライセンス:** Windows 10/11 64-bit PC版専用。[MIT License](LICENSE) のもと無保証 (**AS IS**) で提供されます。

```text
+----------------------------------+          localhost:8765 (HTTP)         +-----------------------------------------+
| Genshin-Helper Pure-Rust (Win64) | <====================================> | Chrome / Edge / Brave / Firefox (140+)  |
|  GenshinHelper.exe (0 ext DLLs)  |   Lossless /poll?since=<seq> ring buf  |  Extension (MV3 + Signed Firefox .xpi)  |
|  - Passive WGC HDR / GDI SRCCOPY |                                        |  - HoYoLAB, AppSample & Kongying Bridge |
|  - Pure-Rust Map M + Minimap CV  |        Native Messaging (stdio)        |  - 6-Way Cross-Map Sync & Undo Rollback |
|  - Mini-HUD, Live Radar & M-Map  | <------------------------------------> |  - Zero-Throttle Sync & Pin Exporter    |
|  - Local Cache (%LOCALAPPDATA%)  |    GenshinHelperHost.exe (pinned ID)   +-----------------------------------------+
+----------------------------------+
```

- **コミュニティ (Discord):** [Discordサーバーに参加](https://discord.gg/DdA4qyvqH3)
- **開発ドキュメント:** [extension/README.md](extension/README.md) · [CONTRIBUTING.md](CONTRIBUTING.md) · [SECURITY.md](SECURITY.md) · [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)

</details>

---

<a id="support-the-project"></a>

## プロジェクトを支援する

**Genshin-Helper** は **100%無料・オープンソース・広告なし** で、すべての機能を永久に無制限でご利用いただけます。新地域（ナド・クライ、今後のスネージナヤ等）や地下マップ・CV追跡データの継続的な保守には多くの開発時間がかかります。探索の助けになったと感じていただけたら、任意のコーヒー1杯分のご支援がとても励みになります：

| 海外サポーター向け (Ko-fi) | ベトナム国内サポーター向け (MoMo / VietQR) |
| :---: | :---: |
| <a href="https://ko-fi.com/minmories"><img src="https://img.shields.io/badge/Support%20on%20Ko--fi-minmories-FF5E5B?style=for-the-badge&logo=kofi&logoColor=white" alt="Support on Ko-fi" /></a><br/><br/><strong>Ko-fi:</strong> <https://ko-fi.com/minmories><br/><strong>GitHub Sponsors:</strong> <code>@tuanminh26596</code> <em>(審査中)</em><br/><strong>Discord:</strong> <https://discord.gg/DdA4qyvqH3><br/><br/><sub>100%任意のご支援です — ご利用と応援ありがとうございます！</sub> | <img src="assets/donate/momo_qr.jpg" alt="MoMo VietQR サポート" width="180" /><br/><sub>MoMoまたはベトナム国内銀行アプリで読み取り</sub> |
