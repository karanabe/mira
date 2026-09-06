# mira — Markdown preview

A **strong**, *emphasized*, ~~struck~~ paragraph with `inline code`.
Soft
break, then a hard break.  
Next line, with [a local link](guide.markdown#日本語) and [an external link](https://example.com "Example").

## 日本語

日本語・全角ＡＢＣ・é・👩‍💻・🇯🇵・🙂 are readable here.

## 日本語

> A quotation with **nested** content.
>
> - quoted item
>   - nested item

3. Ordered entry
4. Next entry
   - [ ] An open task
   - [x] A finished task

| Left | Center | Right |
| :--- | :---: | ---: |
| 日本語 | é | 👩‍💻 |
| [table link](#日本語) | content | 42 |

```rust
fn main() {
    println!("hello, mira");
}
```

```mermaid
flowchart LR
    Markdown --> Mira
    Mira --> Browser
```

![Local picture](picture.png "Local")
![Remote picture](https://example.com/remote.png)

---

<script>alert('literal HTML')</script>

Incomplete **emphasis, [unfinished link](
