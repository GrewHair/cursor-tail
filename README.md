# cursor-tail

[Neovide's animated cursor](https://neovide.dev/features.html#animated-cursor) for
**Emacs 31 on Windows**: when the cursor jumps, a tail shows where it came from.

**This is a stopgap until Emacs 32.** Emacs 31 can't draw over its own text, so a small
helper program draws the tail in a see-through window on top. Emacs 32 adds canvas
images, which let [smear-cursor](https://github.com/Daskeladden/smear-cursor) do this
in Emacs itself. Once you have Emacs 32, try that one first.

## Install

Doom Emacs, in `packages.el`:

```elisp
(package! cursor-tail :recipe (:host github :repo "GrewHair/cursor-tail"))
```

and in `config.el`:

```elisp
(add-hook 'doom-first-input-hook #'cursor-tail-mode)
```

Other Emacs, in `init.el`:

```elisp
(use-package cursor-tail
  :vc (:url "https://github.com/GrewHair/cursor-tail")
  :config (cursor-tail-mode 1))
```

The first start downloads the helper (under 1 MB) from this repo's
[releases](https://github.com/GrewHair/cursor-tail/releases), where GitHub Actions
builds it from the source here. The package refuses a file with the wrong SHA-256.
To use your own build, set `cursor-tail-program`.

It follows the cursor everywhere in an Emacs window: insert mode, the minibuffer
(`:`, `/`, `M-x`) and from one split to another. Not from one frame to another.

## Settings

| Variable | Default | Meaning |
|---|---|---|
| `cursor-tail-seconds` | 0.15 | how long the tail takes to catch up |
| `cursor-tail-short-seconds` | 0.04 | the same for one or two characters, such as typing; 0 is off |
| `cursor-tail-trail` | 1.0 | 1: only the tail lags; 0: the cursor flies as one block |

The defaults are Neovide's. The colour is your cursor's.

## How it works

- `cursor-tail.el` sends the cursor's place after each command, once Emacs has redrawn.
- `src/motion.rs` moves the four corners (ported from Neovide), `src/paint.rs` fills the
  shape, `src/overlay.rs` shows it. The window ignores clicks and never takes the focus.
- The helper sleeps when nothing moves and ends when Emacs does. If it crashes, you
  only lose the tail.

One difference from Neovide: Emacs still draws the real cursor, so the letter under it
shows at the new place at once.

## Build

`cargo build --release` on Windows. No dependencies besides Rust.
Elsewhere, `cargo run -- DIR 100 80 850 600` writes the frames of one jump as pictures.

## License

MIT. The motion is Neovide's, also MIT; see [LICENSE](LICENSE).
