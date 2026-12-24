;;; cursor-tail.el --- Neovide's cursor tail for Emacs on Windows and Wayland -*- lexical-binding: t; -*-

;; Copyright (c) 2026 GrewHair
;; SPDX-License-Identifier: MIT
;; Version: 0.3.0
;; Package-Requires: ((emacs "31.1"))
;; Keywords: convenience, frames
;; URL: https://github.com/GrewHair/cursor-tail

;;; Commentary:

;; When the cursor jumps, a tail shows where it came from, as in Neovide:
;; https://neovide.dev/features.html#animated-cursor
;;
;; Emacs 31 can't draw over its own text, so on Windows a small program draws the tail in
;; a see-through window on top. Emacs only tells it where the cursor is. If the program
;; breaks, you lose the tail and nothing else.
;;
;; On Linux it's for Emacs with GTK 3 on Wayland ("pgtk"; also in WSL). No program can draw
;; over another one's window there, so a small library in Emacs does it.
;;
;; The program or library is downloaded once, from this package's GitHub releases, and
;; checked against `cursor-tail--sha256'.
;;
;; Needs Emacs 31, for `window-cursor-info'.
;;
;; See also:
;; - https://github.com/Daskeladden/smear-cursor: no extra program, but Emacs 32.
;; - https://github.com/RadioNoiseE/lolipop (macOS) and its Windows port
;;   https://github.com/Master-Hash/lolipop-rs: the same idea, inside Emacs itself.

;;; Code:

(require 'subr-x)

(defgroup cursor-tail nil
  "A tail behind the cursor when it jumps."
  :group 'convenience
  :prefix "cursor-tail-")

(defcustom cursor-tail-program nil
  "The program that draws the tail; on Linux, the library.
Nil: download it when it is first needed."
  :type '(choice (const :tag "Download" nil) file))

(defconst cursor-tail--version "0.3.0"
  "Which release of the program to download.")

(defconst cursor-tail--windows (eq system-type 'windows-nt))

(defconst cursor-tail--file (if cursor-tail--windows "cursor-tail.exe" "cursor-tail-gtk-x64.so")
  "What to download.")

(defconst cursor-tail--sha256
  (if cursor-tail--windows
      "89f1399104b1d67b42839fe081d820add9cae8dfa377ad54e6722e46984fcd56"
    "cb9726c7674c06209c0c8ca185eb0ccee5afd2cc1680b91d18f03cca9cdf47b3")
  "The fingerprint of that file. Anything else is refused.")

(defcustom cursor-tail-seconds 0.15
  "How long the tail takes to catch up. Neovide: 0.15."
  :type 'number)

(defcustom cursor-tail-short-seconds 0.04
  "The same for one or two characters sideways, such as typing. Neovide: 0.04.
0 turns the tail off for those."
  :type 'number)

(defcustom cursor-tail-trail 1.0
  "From 0 to 1. At 1 only the tail lags, as in Neovide."
  :type 'number)

(declare-function window-cursor-info "window.c" (&optional window))
(declare-function cursor-tail-gtk-move "cursor-tail-gtk" (line)) ; our library

(defvar cursor-tail--process nil)
(defvar cursor-tail--timer nil)
(defvar cursor-tail--last nil "The last line sent, to not repeat it.")

(defun cursor-tail--sha256-of (file)
  "The fingerprint of FILE."
  (with-temp-buffer
    (set-buffer-multibyte nil)
    (insert-file-contents-literally file)
    (secure-hash 'sha256 (current-buffer))))

(defun cursor-tail--find-program ()
  "Return the path of the program or library. Download it if needed."
  (or cursor-tail-program
      (let* ((name (format "%s-%s" cursor-tail--version cursor-tail--file))
             (file (expand-file-name name (locate-user-emacs-file "cursor-tail/")))
             (part (concat file ".part")))
        (unless (file-exists-p file)
          (message "Downloading %s..." name)
          (make-directory (file-name-directory file) t)
          (url-copy-file (format "https://github.com/GrewHair/cursor-tail/releases/download/v%s/%s"
                                 cursor-tail--version cursor-tail--file)
                         part t)
          (unless (equal (cursor-tail--sha256-of part) cursor-tail--sha256)
            (delete-file part)
            (error "The downloaded file isn't the expected one"))
          (rename-file part file t)
          (message "Downloading %s...done" name))
        file)))

(defun cursor-tail--color ()
  "The cursor's colour as RRGGBB."
  (apply #'format "%02x%02x%02x"
         (mapcar (lambda (c) (/ c 256))
                 (or (color-values (or (frame-parameter nil 'cursor-color) "white"))
                     '(65535 65535 65535)))))

(defun cursor-tail--line ()
  "Describe the cursor for the program, or return nil if it can't be seen."
  (when-let* ((info (and (display-graphic-p) (window-cursor-info)))
              ((aref info 0)))
    ;; X counts from the text, Y from the top of the window, header line included.
    (pcase-let ((`[,_ ,x ,y ,w ,h ,_] info)
                (left (nth 0 (window-inside-pixel-edges)))
                (top (nth 1 (window-pixel-edges))))
      ;; Underline and hollow cursors have no width here.
      (when (<= w 0) (setq w (frame-char-width)))
      (when (and (>= x 0) (>= y 0) (> h 0))
        (format "%s %d %d %d %d %s %s %s %s %d\n"
                (if cursor-tail--windows (frame-parameter nil 'window-id) 0)
                (+ left x) (+ top y) w h
                (cursor-tail--color)
                cursor-tail-seconds cursor-tail-short-seconds cursor-tail-trail
                (frame-char-width))))))

(defun cursor-tail--send ()
  "Tell the program where the cursor is now."
  (setq cursor-tail--timer nil)
  (condition-case err
      (let ((line (cursor-tail--line)))
        (when (and line (not (equal line cursor-tail--last)))
          (setq cursor-tail--last line)
          (if cursor-tail--windows
              (when (process-live-p cursor-tail--process)
                (process-send-string cursor-tail--process line))
            (cursor-tail-gtk-move line))))
    (error (cursor-tail--give-up (error-message-string err)))))

(defun cursor-tail--start ()
  "Start the program, or load the library."
  (unless (fboundp 'window-cursor-info) (error "It needs Emacs 31"))
  (cond (cursor-tail--windows
         (setq cursor-tail--process
               (make-process :name "cursor-tail" :command (list (cursor-tail--find-program))
                             :connection-type 'pipe :noquery t :coding 'no-conversion
                             :sentinel #'cursor-tail--sentinel)))
        ((not (featurep 'pgtk)) (error "On Linux it needs an Emacs with GTK 3 for Wayland (pgtk)"))
        ((featurep 'cursor-tail-gtk))   ; loaded before; it can't be unloaded
        ((not (fboundp 'module-load)) (error "This Emacs can't load libraries"))
        (t (module-load (cursor-tail--find-program)))))

(defun cursor-tail--schedule ()
  "Send the cursor's place once Emacs has drawn it, which is after this command."
  (unless (or cursor-tail--timer executing-kbd-macro)
    ;; A normal timer can fire before Emacs redraws, and then we'd send the old
    ;; place. An idle timer waits for that.
    (setq cursor-tail--timer (run-with-idle-timer 0 nil #'cursor-tail--send))))

(defun cursor-tail--give-up (why)
  "Turn the tail off and say WHY."
  (cursor-tail-mode -1)
  (display-warning 'cursor-tail (format "The cursor tail is off: %s" why)))

(defun cursor-tail--sentinel (process event)
  "Give up when PROCESS ends by itself. EVENT says how."
  (when (and (eq process cursor-tail--process) (not (process-live-p process)))
    (cursor-tail--give-up (format "its program stopped (%s)" (string-trim event)))))

;;;###autoload
(define-minor-mode cursor-tail-mode
  "Show a tail behind the cursor when it jumps."
  :global t
  (remove-hook 'post-command-hook #'cursor-tail--schedule)
  (when cursor-tail--timer (cancel-timer cursor-tail--timer))
  (let ((old cursor-tail--process))
    (setq cursor-tail--timer nil cursor-tail--last nil cursor-tail--process nil)
    (when (process-live-p old) (delete-process old)))
  (when cursor-tail-mode
    (condition-case err
        (progn
          (cursor-tail--start)
          (add-hook 'post-command-hook #'cursor-tail--schedule))
      (error (cursor-tail--give-up (error-message-string err))))))

(provide 'cursor-tail)
;;; cursor-tail.el ends here
