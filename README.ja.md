# img2avifwebp

画像を **WebP** または **AVIF** に変換するシンプルなGUIツールです。  
画像ファイルまたはフォルダをウィンドウへ **ドラッグ＆ドロップ**するだけで変換できます。

Rust + egui/eframe で実装されています。

English README → [README.md](README.md)

---

## 主な機能

- 画像ファイル / フォルダの **ドラッグ＆ドロップ**
- **WebP / AVIF** への変換
- Rayonによる **並列エンコード**
- フォルダ変換時の **ディレクトリ構造維持**
- **常に最前面表示**オプション
- **言語切替（English / 日本語）**

---

## ダウンロード

ビルド済みバイナリは **Releases ページ**からダウンロードできます。

ダウンロードしたZIPを展開し、`img2avifwebp.exe` を実行してください。  
`lang` フォルダは exe と同じ場所に配置する必要があります。

---

## 動作環境

現在は **Windows環境でのみ検証**しています。  
macOS / Linux 向けのビルドは提供していません。

---

## 対応入力形式

推奨入力形式: jpg / jpeg / png  
その他の形式も処理できる場合がありますが、使用しているエンコーダの仕様に依存します。

---

## 使い方

1. アプリケーションを起動  
2. 出力形式（WebP / AVIF）を選択  
3. 画像またはフォルダをウィンドウへドラッグ＆ドロップ

エンコードの進行状況はステータスバーに表示されます。

---

## 同梱エンコーダ

このアプリケーションには、各プロジェクトのライセンスに基づいて再配布可能なサードパーティエンコーダが同梱されています。

- **cwebp**（WebPエンコーダ）
- **avifenc**（AVIFエンコーダ）

プロジェクトページ:

- https://developers.google.com/speed/webp
- https://github.com/AOMediaCodec/libavif

---

## 設定

言語設定は次の場所に保存されます。

| OS | 保存場所 |
|---|---|
| Windows | `%APPDATA%/img2avifwebp` |
| macOS | `~/Library/Application Support/img2avifwebp` |
| Linux | `$XDG_CONFIG_HOME/img2avifwebp` または `~/.config/img2avifwebp` |

---

## ライセンス

MIT License
