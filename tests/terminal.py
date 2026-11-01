#!/usr/bin/env python3
"""Unix PTY acceptance suite. Requires pyte solely to inspect terminal screens."""
import codecs
import fcntl
import os
import pathlib
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
import pyte
from wcwidth import wcswidth

BINARY = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else 'target/debug/mira').resolve()

def exercise(mode, silent=False, terminate=False):
    with tempfile.TemporaryDirectory() as temp:
        root = pathlib.Path(temp)
        source = '# Before\n\n[Guide](guide.md#destination)\n\n' + 'A paragraph for scrolling.\n\n' * 80
        (root / 'README.md').write_text(source)
        (root / 'docs').mkdir()
        (root / 'docs' / 'search.md').write_text('# Search target\n\nWorkspace needle appears here.\n\nA second Workspace needle.')
        (root / 'guide.md').write_text('# Guide\n\n## Destination\n\nReached the destination.')
        (root / 'diagrams.md').write_text('# Diagrams\n\n```mermaid\nflowchart LR\nA[Start] --> B[Done]\n```\n\n```mermaid\nsequenceDiagram\nparticipant Earth\nparticipant Mira\nEarth->>Mira: Ping\nMira-->>Earth: Pong\n```\n\n```mermaid\nstateDiagram-v2\n[*] --> Cruise\nCruise --> Orbit: Arrived\n```')
        tcp_diagram = (pathlib.Path(__file__).resolve().parents[1] / 'crates/markdown-ratatui/tests/fixtures/tcp-forwarding.mmd').read_text()
        (root / 'tcp.md').write_text('# TCP forwarding\n\n```mermaid\n' + tcp_diagram + '```\n')
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 24, 100, 0, 0))
        original = termios.tcgetattr(slave)
        screen = pyte.Screen(100, 24); stream = pyte.Stream(screen)
        decoder = codecs.getincrementaldecoder('utf-8')('replace')
        args = [str(BINARY), '--root', str(root), '--watch', mode, '--poll-interval', '100']
        if silent:
            args.append('--no-notifications')
        terminal_env = {**os.environ, 'TERM': 'xterm-256color'}
        terminal_env.pop('NO_COLOR', None)  # Exercise diagram colors even in monochrome CI environments.
        process = subprocess.Popen(args, stdin=slave, stdout=slave, stderr=slave, env=terminal_env, close_fds=True)
        def text():
            # pyte leaves empty continuation cells when a cursor-addressed
            # redraw replaces Japanese text with blanks; its display property
            # crashes on those orphan cells. Read them as terminal blanks.
            rows = []
            for y in range(screen.lines):
                row = []; x = 0
                while x < screen.columns:
                    data = screen.buffer[y][x].data or ' '
                    row.append(data)
                    x += max(1, wcswidth(data))
                rows.append(''.join(row))
            return '\n'.join(rows)
        def wait(predicate, description, timeout=8):
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                rendered = text()
                if predicate(rendered):
                    return rendered
                ready, _, _ = select.select([master], [], [], min(.15, max(0, deadline-time.monotonic())))
                if ready:
                    try:
                        data = os.read(master, 65536)
                    except OSError:
                        break
                    stream.feed(decoder.decode(data))
                if process.poll() is not None:
                    break
            raise AssertionError(description + '\n' + text())
        try:
            wait(lambda t: 'Before' in t, 'initial rendered Markdown')
            os.write(master, b'20j')
            wait(lambda t: 'row 21' in t, 'scroll to row 21')
            (root / 'save.tmp').write_text(source.replace('# Before', '# After'))
            (root / 'save.tmp').replace(root / 'README.md')
            if not silent:
                wait(lambda t: 'Updated' in t, 'visible update notification')
                assert 'row 21' in text(), text()
            os.write(master, b'gg')
            wait(lambda t: 'After' in t, 'actual body reloaded')
            if silent:
                assert 'Updated' not in text()
            os.write(master, b'\t')
            wait(lambda t: 'Link 1/1' in t, 'keyboard link selection')
            os.write(master, b'\r')
            wait(lambda t: 'Reached the destination' in t, 'relative document anchor navigation')
            os.write(master, b'\x7f')
            wait(lambda t: 'After' in t, 'history back')
            os.write(master, b'/paragraph\r')
            wait(lambda t: 'Match 1/80' in t, 'document text search')
            os.write(master, b'n')
            wait(lambda t: 'Match 2/80' in t, 'next search match')
            os.write(master, b'N')
            wait(lambda t: 'Match 1/80' in t, 'previous search match')
            os.write(master, b'/q')
            wait(lambda t: '/q▏' in t, 'search prompt accepts q literally')
            os.write(master, b'\x1b')
            wait(lambda t: 'Match 1/80' in t, 'Escape cancels search')
            os.write(master, b' ffdiagrams\r')
            wait(lambda t: 'A: Start' in t and '-->' in t, 'Mermaid ASCII flowchart')
            assert 'flowchart LR' not in text(), text()
            os.write(master, b'/Pong\r')
            wait(lambda t: 'Match 1/1' in t and 'Pong' in t, 'sequence ASCII and search')
            assert '<....' in text(), text()
            os.write(master, b'/Orbit\r')
            wait(lambda t: 'Match 1/1' in t and 'Orbit' in t and 'Arrived' in t, 'state ASCII and search')
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 20, 50, 0, 0))
            process.send_signal(signal.SIGWINCH)
            wait(lambda t: 'row ' in screen.display[19], 'terminal handles resize')
            os.write(master, b'gg')
            wait(lambda t: 'Diagrams' in t and 'A: Start' in t, 'diagram layout after resize')
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 24, 100, 0, 0))
            process.send_signal(signal.SIGWINCH)
            wait(lambda t: 'row ' in screen.display[23], 'terminal handles restored size')
            os.write(master, b' fftcp\r')
            wait(lambda t: 'TCP forwarding' in t and '宛先IP:portへのSYN' in t, 'reported TCP sequence renders as ASCII')
            assert 'Mermaid source' not in text(), text()
            diagram_colors = {cell.fg for row in screen.buffer.values() for cell in row.values() if cell.data in '+|-'}
            # pyte names ANSI colors but resolves the equivalent 256-color SGR to RGB.
            assert diagram_colors & {'magenta', 'cd00cd'}, (diagram_colors, text())
            os.write(master, b'/else timeout\rzt')
            wait(lambda t: '+-else timeout' in t and 'Established=false, Reset=false' in t, 'multiple alternative branches retain conditions and messages')
            os.write(master, b'G')
            wait(lambda t: '+-end alt' in t and 'SYN-ACK/RST' in t, 'final branch note and closing frame')
            os.write(master, b'\x7f')
            wait(lambda t: 'mira · diagrams.md' in t, 'return from sequence regression fixture')
            os.write(master, b'\x1bOP')
            wait(lambda t: 'Help' in t and 'never quits' in t, 'help')
            os.write(master, b'\x1b')
            wait(lambda t: 'Help · Esc' not in t and 'Diagrams' in t, 'Escape closes help')
            os.write(master, b' ')
            wait(lambda t: 'Space →' in t, 'leader hint, not page scrolling')
            os.write(master, b'fgWorkspace needle')
            wait(lambda t: '2 matches' in t and 'docs/search.md' in t, 'search all Markdown files')
            assert 'Match preview' in text(), text()
            os.write(master, b'\x0a\r')  # Ctrl-j selects the second occurrence; Enter opens it.
            wait(lambda t: 'mira · docs/search.md' in t and 'Match 2/2' in t, 'open exact workspace hit')
            os.write(master, b'N')
            wait(lambda t: 'Match 1/2' in t, 'workspace result enables document search')
            os.write(master, b' n')
            wait(lambda t: 'Directories' in t and 'search.md' in t and 'docs/' in t, 'leader opens expanded directory list')
            os.write(master, b'\x0e')
            wait(lambda t: 'Directories' not in t and 'Workspace needle' in t, 'Ctrl-n toggles directory list')
            os.write(master, b'\x0e')
            wait(lambda t: 'Directories' in t, 'Ctrl-n opens directory list')
            os.write(master, b'\x1b')
            wait(lambda t: 'Directories' not in t, 'Escape closes directory list')
            os.write(master, b' ffguide')
            wait(lambda t: 'Find files' in t and 'guide.md' in t and '1 files' in t, 'leader filename search')
            os.write(master, b'\x1b')
            wait(lambda t: 'NORMAL' in t, 'picker normal mode')
            (root / 'guide.md').rename(root / 'renamed.md')
            wait(lambda t: 'No matching Markdown' in t, 'list updates after rename')
            if terminate:
                process.send_signal(signal.SIGTERM)
            else:
                os.write(master, b'q')
            process.wait(timeout=5)
            assert process.returncode == 0
            restored = termios.tcgetattr(slave)
            assert restored == original, (original, restored)
            print(mode + (' silent' if silent else '') + ': PTY Mermaid/Vim/leader/workspace search/tree/resize/reload/terminal restore passed')
        finally:
            if process.poll() is None:
                process.terminate(); process.wait(timeout=5)
            os.close(master); os.close(slave)

if __name__ == '__main__':
    result = subprocess.run([str(BINARY)], capture_output=True, text=True)
    assert result.returncode != 0 and 'mira --ui web' in result.stderr
    exercise('native')
    exercise('poll', silent=True, terminate=True)
