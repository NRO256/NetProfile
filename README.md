# NetProfile v0.4.1 - ユーザーマニュアル

- 対象OS: Windows 10 / Windows 11 (64bit / x64)
- 作成者: NRO / Antigravity
- ライセンス: MIT License
- 公開ポータルサイト: https://nro256.github.io/portal/
- 配布元: https://github.com/NRO256/NetProfile/releases
- 実行ファイル構成:
  - `netprofile.exe`（UI 本体、617,984 バイト / 約 604 KB、通常ユーザー権限・CRT 静的リンク）
  - `netprofile-apply.exe`（特権設定適用ワーカー、476,672 バイト / 約 465 KB、管理者権限・CRT 静的リンク）

## 1. 概要と特徴
NetProfile は、Windows のネットワークアダプタにおける IPv4 / IPv6 の構成（IP アドレス、サブネットマスク／プレフィックス長、デフォルトゲートウェイ、DNS サーバー）を、「自宅」「職場」などの登録地点ごとのプロファイルとして管理し、安全に切り替えできるツールです。

- **レジストリ不使用・インストーラー不要**: 自アプリの設定はレジストリへ一切書き込まず、展開フォルダごと削除するだけで完全にアンインストールできます（既存 TCP/IP 設定の補助確認には読み取り専用参照のみを使用します）。
- **最小特権の 2-EXE 分離構成**: プロファイルの閲覧・作成・編集や現在のネットワーク状態確認は通常権限（`netprofile.exe`）で行い、設定を「適用」または「直前へ戻す」実行時のみ `netprofile-apply.exe` が UAC 昇格して動作します。
- **IPv4 / IPv6 の独立設定と自動構成の正確な判別・パブリック DNS プリセット選択**: IPv4・IPv6・DNS のそれぞれで「変更しない」「自動取得（DHCP / SLAAC・DHCPv6）」「固定設定」を選択できます。v0.4.0 では手動 DNS 設定時に、従来の自由な手入力に加えて著名なパブリック DNS（Google / Cloudflare［標準・マルウェア対策・ファミリー保護］/ Quad9 / OpenDNS［Home・ファミリー保護］/ AdGuard［広告ブロック・ファミリー保護］の 5 事業者・9 プリセット、IPv4・IPv6 双方）をドロップダウンから 1 回で自動入力でき、入力内容の手動編集・既存プロファイル読込とも双方向同期します。またレジストリ `NameServer` と `prefix_origin` の判別により、DHCP 環境での自動 DNS 誤固定、DHCP＋手動 DNS の取り込み欠落、SLAAC IPv6 の誤固定化を防ぎます。
- **安全機能と平易な診断案内**: 適用前にマルチホーム対応スナップショット（`last_snapshot.ini`）をローカル日時・要約付きで自動保存し、適用途中の失敗時は同一特権のまま即座に自動ロールバックします。適用後も確認ダイアログで復元内容を確認した上で「直前へ戻す (`Ctrl+Z`)」を実行できます。
- **スクリーンリーダー・キーボード・Windows 11 ダークモード対応**: Win32 標準コントロール、UI Automation 読み上げ通知（`UiaRaiseNotificationEvent`）、複数行読み取り専用 EDIT の `Tab` 脱出、IME 変換確定 `Enter` 誤爆保護、Per-Monitor V2 高 DPI（論理サイズ基準・ウィンドウ位置復元・モーダル DPI 追従）、Windows 11 ダークモード動的追従（ハイコントラスト優先委譲）、独自マルチサイズアイコン、仮想 ListView（`LVS_OWNERDATA`）、非同期アダプタ取得、適用時ステップ進捗バー、インメモリ PCM サイン波による控えめな音声通知（オン／オフ切替可）を備えています。
- **多重起動防止**: 通常起動時は名前付き Mutex により二重起動を防ぎ、既起動ウィンドウを前面表示します（複数ウィンドウ起動が必要な検証時は `--multi` 引数を指定してください）。

## 2. 導入・アンインストール方法
1. 任意の書き込み可能なフォルダに `netprofile.exe` と `netprofile-apply.exe` を同じフォルダへ配置します。
2. `netprofile.exe` を実行して起動します。
3. アンインストール時は、配置したフォルダごと削除するだけで完了します（保護フォルダ配置時は `%LOCALAPPDATA%\NetProfile\` へ設定が保存されます）。

## 3. 主な操作とキーボードショートカット
- `Enter`（プロファイル一覧フォーカス時）: 選択中のプロファイルを適用
- `Ctrl+N`: プロファイルの新規作成
- `Ctrl+Shift+N`: 現在選択中のアダプタ設定からプロファイルを作成
- `F2` / ダブルクリック: 選択中のプロファイルを編集
- `Ctrl+D`: 選択中のプロファイルを複製
- `Alt+Up` / `Alt+Down`（一覧フォーカス時）: プロファイルを上へ／下へ並び替え
- `Delete`（一覧フォーカス時）: 選択中のプロファイルを削除
- `Ctrl+Z`: 直前のネットワーク状態へ戻す（確認ダイアログに取得日時・復元内容を表示）
- `F5`: アダプタ一覧と現在のネットワーク設定を更新
- `Ctrl+Shift+C`: 現在のネットワーク設定をクリップボードへコピー
- `Ctrl+A`: 現在のネットワーク設定欄や閲覧ダイアログ等のテキスト全選択
- `Shift+F10` / アプリケーションキー: コンテキストメニュー表示
- `Alt+F4`: 終了
- ヘルプメニュー: 「公開ポータルサイトを開く」「ダウンロード・リリースページを開く」「キーボードショートカット一覧」「バージョン情報」

## 4. 動作時自動生成ファイル
- `config.ini`: ウィンドウサイズ・位置・音声通知・確認設定等
- `profiles.ini`: 登録プロファイル一覧（出現順を並び順として保持、UTF-8 BOM 付き読み込み対応）
- `last_snapshot.ini`: 直前適用前のネットワーク状態スナップショット
- `netprofile_error.log`: ローカル時刻付きエラーログ（256 KiB 超過時に `.bak` へ自動ローテーション）

## 5. 開発者向けビルド・テスト手順
```powershell
Set-Location C:\Antigravity\Projects\NetProfile
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --lib
cargo test --bin netprofile
cargo test --test v020_brushup
cargo build --release
```

## 6. ライセンス
MIT License（詳細は [LICENSE](./LICENSE) を参照してください）。
