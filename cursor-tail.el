;;; cursor-tail.el --- Neovide's cursor tail for Emacs on Windows -*- lexical-binding: t; -*-

;; Copyright (c) 2026 GrewHair
;; SPDX-License-Identifier: MIT
;; Version: 0.1.0
;; Package-Requires: ((emacs "31.1"))
;; Keywords: convenience, frames
;; URL: https://github.com/GrewHair/cursor-tail

;;; Commentary:

;; When the cursor jumps, a tail shows where it came from, as in Neovide:
;; https://neovide.dev/features.html#animated-cursor
;;
;; Emacs 31 can't draw over its own text, so a small program draws the tail in a
;; see-through window on top. Emacs only tells it where the cursor is. If the
;; program breaks, you lose the tail and nothing else. It is downloaded once, from
;; this package's GitHub releases, and checked against `cursor-tail--sha256'.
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
  "The program that draws the tail. Nil: download it when it is first needed."
  :type '(choice (const :tag "Download" nil) file))

(defconst cursor-tail--version "0.1.0"
  "Which release of the program to download.")

(defconst cursor-tail--sha256 "d8e6afaaa86cc2f7a723e469d3917a92e3aaa54a9b20b57c38cf64914b9db441"
  "The fingerprint of that program. Anything else is refused.")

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
  "Return the program's path. Download it if needed."
  (or cursor-tail-program
      (let* ((name (format "cursor-tail-%s.exe" cursor-tail--version))
             (file (expand-file-name name (locate-user-emacs-file "cursor-tail/")))
             (part (concat file ".part")))
        (unless (file-exists-p file)
          (message "Downloading %s..." name)
          (make-directory (file-name-directory file) t)
          (url-copy-file (format "https://github.com/GrewHair/cursor-tail/releases/download/v%s/cursor-tail.exe"
                                 cursor-tail--version)
                         part t)
          (unless (equal (cursor-tail--sha256-of part) cursor-tail--sha256)
            (delete-file part)
            (error "The downloaded program isn't the expected one"))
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
                (frame-parameter nil 'window-id)
                (+ left x) (+ top y) w h
                (cursor-tail--color)
                cursor-tail-seconds cursor-tail-short-seconds cursor-tail-trail
                (frame-char-width))))))

(defun cursor-tail--send ()
  "Tell the program where the cursor is now."
  (setq cursor-tail--timer nil)
  (condition-case err
      (when (process-live-p cursor-tail--process)
        (let ((line (cursor-tail--line)))
          (when (and line (not (equal line cursor-tail--last)))
            (setq cursor-tail--last line)
            (process-send-string cursor-tail--process line))))
    (error (cursor-tail--give-up (error-message-string err)))))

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
          (unless (eq system-type 'windows-nt) (error "It only works on Windows"))
          (unless (fboundp 'window-cursor-info) (error "It needs Emacs 31"))
          (setq cursor-tail--process
                (make-process :name "cursor-tail" :command (list (cursor-tail--find-program))
                              :connection-type 'pipe :noquery t :coding 'no-conversion
                              :sentinel #'cursor-tail--sentinel))
          (add-hook 'post-command-hook #'cursor-tail--schedule))
      (error (cursor-tail--give-up (error-message-string err))))))

(provide 'cursor-tail)
;;; cursor-tail.el ends here
