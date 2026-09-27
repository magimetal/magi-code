"""Small fixed-grid ANSI observer for the ASCII markers in PTY profiling.

Not a terminal emulator or a Unicode/display compatibility test. Unknown cursor
operations fail closed instead of silently producing convincing timing results.
"""
import codecs
import unicodedata


class MarkerScreen:
    def __init__(self, width=160, height=48):
        self.width, self.height = width, height
        self.cells = [[" "] * width for _ in range(height)]
        self.x = self.y = 0
        self.saved = (0, 0)
        self.escape = ""
        self.decoder = codecs.getincrementaldecoder("utf-8")("replace")
        self.alternate = False
        self.synchronized = False
        self.cursor_queries = 0

    def contains(self, marker):
        return not self.synchronized and not self.escape and marker in self.text()

    def text(self):
        return "\n".join("".join(row) for row in self.cells)

    def feed(self, data):
        for char in self.decoder.decode(data):
            if self.escape:
                self.escape += char
                if len(self.escape) > 4096:
                    raise ValueError("oversized terminal escape")
                if self.escape.startswith("\x1b]"):
                    if char == "\x07" or self.escape.endswith("\x1b\\"):
                        self.escape = ""
                elif self.escape.startswith("\x1b["):
                    if len(self.escape) > 2 and "@" <= char <= "~":
                        self.csi(self.escape[2:-1], char)
                        self.escape = ""
                elif len(self.escape) == 2 and char not in "[]":
                    if char == "7":
                        self.saved = self.x, self.y
                    elif char == "8":
                        self.x, self.y = self.saved
                    elif char not in "=>":
                        raise ValueError(f"unsupported escape {self.escape!r}")
                    self.escape = ""
            elif char == "\x1b":
                self.escape = char
            elif char == "\r":
                self.x = 0
            elif char == "\n":
                self.y = min(self.y + 1, self.height - 1)
            elif char == "\b":
                self.x = max(0, self.x - 1)
            elif char == "\t":
                self.x = min(self.width - 1, (self.x // 8 + 1) * 8)
            elif char >= " " and char != "\x7f":
                if unicodedata.combining(char):
                    continue
                if self.x >= self.width:
                    self.x, self.y = 0, min(self.y + 1, self.height - 1)
                self.cells[self.y][self.x] = char
                width = 2 if unicodedata.east_asian_width(char) in ("W", "F") else 1
                if width == 2 and self.x + 1 < self.width:
                    self.cells[self.y][self.x + 1] = ""
                self.x += width

    def csi(self, params, action):
        if action in "mnhlqtuc" and (action != "u" or params.startswith((">", "<", "?"))):
            if params == "6" and action == "n":
                self.cursor_queries += 1
            elif params == "?2026" and action in "hl":
                self.synchronized = action == "h"
            elif params == "?1049" and action in "hl":
                self.alternate = action == "h"
                if self.alternate:
                    self.cells = [[" "] * self.width for _ in range(self.height)]
            return
        values = [int(p or 0) for p in params.split(";")] if params else [0]
        n = values[0] or 1
        if action in "Hf":
            self.y = min(self.height - 1, n - 1)
            self.x = min(self.width - 1, ((values[1] or 1) if len(values) > 1 else 1) - 1)
        elif action == "G":
            self.x = min(self.width - 1, n - 1)
        elif action == "d":
            self.y = min(self.height - 1, n - 1)
        elif action in "ABCD":
            dx, dy = {"A": (0, -n), "B": (0, n), "C": (n, 0), "D": (-n, 0)}[action]
            self.x = max(0, min(self.width - 1, self.x + dx))
            self.y = max(0, min(self.height - 1, self.y + dy))
        elif action == "K":
            first, last = (self.x, self.width) if values[0] == 0 else (0, self.x + 1) if values[0] == 1 else (0, self.width)
            self.cells[self.y][first:last] = [" "] * (last - first)
        elif action == "J":
            first = self.y * self.width + min(self.x, self.width - 1)
            for pos in range(self.width * self.height):
                if values[0] in (2, 3) or (values[0] == 0 and pos >= first) or (values[0] == 1 and pos <= first):
                    self.cells[pos // self.width][pos % self.width] = " "
        elif action == "s":
            self.saved = self.x, self.y
        elif action == "u":
            self.x, self.y = self.saved
        else:
            raise ValueError(f"unsupported CSI {params}{action}")
