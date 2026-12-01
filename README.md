# NetProfile v0.1.0 - ユーザーマニュアル

- 対象OS: Windows 10 / Windows 11 (64bit)
- 作成者: NRO / Antigravity
- ライセンス: MIT License
- 配布元: https://github.com/NRO256/NetProfile/releases
- 実行ファイル構成:
  - `netprofile.exe`（UI 本体、519,168 バイト / 約 507 KB、通常ユーザー権限・CRT 静的リンク）
  - `netprofile-apply.exe`（特権設定適用ワーカー、455,168 バイト / 約 445 KB、管理者権限・CRT 静的リンク）

## 1. 概要と特徴
NetProfile は、Windows のネットワークアダプタにおける IPv4 / IPv6 の構成（IP アドレス、サブネットマスク／プレフィックス長、デフォルトゲートウェイ、DNS サーバー）を、「自宅」「職場」などの登録地点ごとのプロファイルとして管理し、安全に切り替えできるツールです。

- **レジストリ不使用・インストーラー不要**: 自アプリの設定はレジストリに書き込まず、展開フォルダごと削除するだけで完全にアンインストールできます。
- **最小特権の 2-EXE 分離構成**: プロファイルの閲覧・作成・編集や現在のネットワーク状態確認は通常権限（`netprofile.exe`）で行い、設定を「適用」または「直前へ戻す」実行時のみ `netprofile-apply.exe` が UAC 昇格して動作します。
- **IPv4 / IPv6 の独立設定と DHCP 対応**: IPv4・IPv6・DNS のそれぞれで「変更しない」「自動取得（DHCP / SLAAC・DHCPv6）」「固定設定」を選択できます。
- **安全機能**: 適用前にマルチホーム対応スナップショット（`last_snapshot.ini`）を自動保存し、適用途中の失敗時は同一特権のまま即座に自動ロールバックします。適用後も「直前へ戻す (`Ctrl+Z`)」で元に戻せます。
- **スクリーンリーダー・キーボード完全対応**: Win32 標準コントロール、UI Automation 読み上げ通知（`UiaRaiseNotificationEvent`）、Per-Monitor V2 高 DPI、ハイコントラスト追従、音声通知オン／オフ切替に対応しています。

## 2. 導入・アンインストール方法
1. 任意の書き込み可能なフォルダに `netprofile.exe` と `netprofile-apply.exe` を同じフォルダへ配置します。
2. `netprofile.exe` を実行して起動します。
3. アンインストール時は、配置したフォルダごと削除するだけで完了します（保護フォルダ配置時は `%LOCALAPPDATA%\NetProfile\` へ保存されます）。

## 3. 主な操作とキーボードショートカット
- `Enter`（プロファイル一覧フォーカス時）: 選択中のプロファイルを適用
- `Ctrl+N`: プロファイルの新規作成
- `Ctrl+Shift+N`: 現在選択中のアダプタ設定からプロファイルを作成
- `F2` / ダブルクリック: 選択中のプロファイルを編集
- `Ctrl+D`: 選択中のプロファイルを複製
- `Alt+Up` / `Alt+Down`（一覧フォーカス時）: プロファイルを上へ／下へ並び替え
- `Delete`（一覧フォーカス時）: 選択中のプロファイルを削除
- `Ctrl+Z`: 直前のネットワーク状態へ戻す
- `F5`: アダプタ一覧と現在のネットワーク設定を更新
- `Shift+F10` / アプリケーションキー: コンテキストメニュー表示
- `Alt+F4`: 終了

## 4. 動作時自動生成ファイル
- `config.ini`: ウィンドウサイズ・音声通知・確認設定等
- `profiles.ini`: 登録プロファイル一覧（出現順を並び順として保持）
- `last_snapshot.ini`: 直前適用前のネットワーク状態スナップショット

## 5. 開発者向けビルド・テスト手順
```powershell
Set-Location C:\Antigravity\Projects\NetProfile
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --lib
cargo test --bin netprofile
cargo build --release
```

## 6. ライセンス
MIT License（詳細は [LICENSE](./LICENSE) を参照してください）。
