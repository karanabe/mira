---
title: Mira の使い方
description: Mira をインストールして、ターミナルとブラウザで 2 つの Markdown ファイルを行き来してみましょう。
sidebar:
  order: 1
tags: [インストール, ターミナル, ブラウザ]
---

Mira は読み取り専用のビューアです。いつものエディタで文章を書きながら、同じフォルダを Mira で開いて表示を確認できます。ここではリポジトリにある登山計画と持ち物リストを使います。

## インストールする

Git と Rust 1.98 以降（Cargo を含む）を用意して、ターミナルで次のコマンドを実行します。

```sh
git clone https://github.com/karanabe/mira.git
cd mira
cargo install --path crates/mira-viewer --locked
mira --version
```

`mira` コマンドが見つからない場合は、Cargo のバイナリのインストール先を `PATH` に追加してください。続きの操作はクローンした `mira` ディレクトリで行います。

## 登山計画を開く

```sh
mira --root docs/example
```

最初に `README.md` が開きます。**Night hike** という見出しの下に、ルート図と行程表が表示されます。

1. `Tab` で **packing list** を選び、`Enter` を押します。`gear.md` の **Before you leave** に移動します。
2. `/` を押して `lantern` と入力し、`Enter` で検索します。`n` を押すたびに、該当する 2 か所を行き来できます。
3. `Backspace` で登山計画に戻り、`q` で終了します。

`F1` でヘルプを開けます。2 ファイルをまとめて検索する方法は[ターミナルでの操作](/ja/guides/terminal/)を参照してください。

## 同じファイルをブラウザで開く

```sh
mira --root docs/example --ui web --open
```

**packing list** をクリックし、**Back** で登山計画に戻ります。ルート図をクリックすると拡大できます。`Esc` で図を閉じ、ターミナルで `Ctrl+C` を押すとサーバーが停止します。

表示された URL を自分で開く場合は `--open` を省きます。検索や表示の切り替えについては[ブラウザでの操作](/ja/guides/browser/)を参照してください。

## 自分のメモを読む

`.md` または `.markdown` ファイルのあるフォルダで `mira` を実行します。Git の管理下にないフォルダでも使えます。別の場所から開く場合は、次の `./notes` を読みたいフォルダのパスに置き換えます。

```sh
mira --root ./notes
```

エディタで段落を書き換えて保存すると、Mira はできるだけ読んでいた位置を保って文書を再読み込みします。ファイルが見つからない場合や変更が反映されない場合は、[ファイルの検出と監視の設定](/ja/reference/cli/)を確認してください。
