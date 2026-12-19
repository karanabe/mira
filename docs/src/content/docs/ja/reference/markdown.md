---
title: Markdown と図表
description: Markdown の文書、表、画像、Mermaid の図がターミナルとブラウザでどう表示されるかを比較します。
sidebar:
  order: 2
tags: [Markdown, Mermaid]
---

どちらの画面でも CommonMark に加えて、表、タスクリスト、取り消し線を表示できます。タスクリストは読み取り専用です。チェックを変更するには、エディタで書き換えて保存してください。HTML はテキストとして表示されます。

## 見出しにリンクする

[登山計画のサンプル](/ja/guides/getting-started/)では、同じフォルダにある別のファイルの **Before you leave** という見出しにリンクしています。

```md
[packing list](gear.md#before-you-leave)
```

リンク先は、リンクを書いたファイルからの相対パスで指定します。同じファイルの見出しには `[Route](#route)` のように書けます。開けないときは、リンク先が[指定したフォルダ](/ja/reference/cli/)内にあり、Mira が検出した Markdown ファイルかどうかを確認します。

## 表と画像

| 内容 | ターミナル | ブラウザ |
| --- | --- | --- |
| 横長の表 | セルを折り返し、収まらない場合は列名と値の一覧に切り替える | 表の中で横にスクロールできる |
| ローカル画像 | 代替テキストを表示する | 指定したフォルダ内の対応画像を表示する |
| Mermaid の図 | 対応する図を文字で描く | 拡大できる図を表示する |

画像には `![夕暮れの湖](photos/lake.jpg)` のように、内容を表す代替テキストと相対パスを指定します。ブラウザではファイルの中身を確認し、PNG、JPEG、GIF、WebP、AVIF を表示します。リモート画像と SVG は対象外です。

## Mermaid のフローチャートを試す

次のブロックを、前後のバッククォートを含めて Markdown ファイルに貼り付けてください。

````md
```mermaid
flowchart LR
    A[Trailhead] --> B[Lake] --> C[Lookout]
```
````

[ターミナル](/ja/guides/terminal/)では、つながりを矢印ごとに分けて描きます。**B: Lake** が 2 回表示されるのは、最初の区間の終点と次の区間の始点が同じ場所だからです。

[ブラウザ](/ja/guides/browser/)ではルート全体を 1 枚の図に描きます。ノードの形を保ち、ライトモードとダークモードに合わせて配色を切り替えます。Mira は [MIT ライセンスの Mermaid 11.17.2](https://github.com/karanabe/mira/blob/master/crates/mira-viewer/assets/vendor/mermaid/LICENSE) を同梱しています。

### ターミナルでソースが表示されるとき

図を描く幅が足りない場合、描画の上限を超えた場合、未対応の構文を使った場合には、理由と元のソースが表示されます。ターミナルの幅を広げるか、ブラウザで開いてみてください。

ターミナルで描画できる図は次のとおりです。

- `graph` と `flowchart` はノードを四角い枠で表示し、色指定は無視します。サブグラフには対応していません。
- `sequenceDiagram` ではメッセージ、注釈、アクティベーションのほか、`alt`、`else`、`opt`、`loop` の入れ子を表示できます。
- `stateDiagram` と `stateDiagram-v2` は単一階層の状態図に対応します。状態を入れ子にするとソースが表示されます。

図のサイズ制限、レイアウト、配色の詳細は[ターミナル用レンダラーのガイド](https://github.com/karanabe/mira/blob/master/crates/markdown-ratatui/README.md#mermaid-fences)を参照してください。
