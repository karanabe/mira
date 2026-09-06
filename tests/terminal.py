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

BINARY = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else 'target/debug/mira').resolve()

def exercise(mode, silent=False, terminate=False):
    with tempfile.TemporaryDirectory() as temp:
        root = pathlib.Path(temp)
        source = '# Before\n\n[Guide](guide.md#destination)\n\n' + 'A paragraph for scrolling.\n\n' * 80
        (root / 'README.md').write_text(source)
        (root / 'guide.md').write_text('# Guide\n\n## Destination\n\nReached the destination.')
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 24, 100, 0, 0))
        original = termios.tcgetattr(slave)
        screen = pyte.Screen(100, 24); stream = pyte.Stream(screen)
        decoder = codecs.getincrementaldecoder('utf-8')('replace')
        args = [str(BINARY), '--root', str(root), '--watch', mode, '--poll-interval', '100']
        if silent:
            args.append('--no-notifications')
        process = subprocess.Popen(args, stdin=slave, stdout=slave, stderr=slave, env={**os.environ, 'TERM': 'xterm-256color'}, close_fds=True)
        def text():
            return '\n'.join(screen.display)
        def wait(predicate, description, timeout=8):
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                if predicate(text()):
                    return text()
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
            os.write(master, b'j' * 20)
            wait(lambda t: 'row 21' in t, 'scroll to row 21')
            (root / 'save.tmp').write_text(source.replace('# Before', '# After'))
            (root / 'save.tmp').replace(root / 'README.md')
            if not silent:
                wait(lambda t: 'Updated' in t, 'visible update notification')
                assert 'row 21' in text(), text()
            os.write(master, b'g')
            wait(lambda t: 'After' in t, 'actual body reloaded')
            if silent:
                assert 'Updated' not in text()
            os.write(master, b'\t')
            wait(lambda t: 'Link 1/1' in t, 'keyboard link selection')
            os.write(master, b'\r')
            wait(lambda t: 'Reached the destination' in t, 'relative document anchor navigation')
            os.write(master, b'b')
            wait(lambda t: 'After' in t, 'history back')
            os.write(master, b'?')
            wait(lambda t: 'Help' in t and 'never quits' in t, 'help')
            for _ in range(4):
                os.write(master, b'\x1b')
                wait(lambda t: process.poll() is None, 'Escape must not quit')
            os.write(master, b'f')
            wait(lambda t: 'Files' in t and 'README.md' in t, 'file panel')
            os.write(master, b'/guide\r')
            wait(lambda t: 'Filter: guide' in t, 'filename filter')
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
            print(mode + (' silent' if silent else '') + ': PTY body/reload/notice/scroll/links/history/help/files/rename/terminal restore passed')
        finally:
            if process.poll() is None:
                process.terminate(); process.wait(timeout=5)
            os.close(master); os.close(slave)

if __name__ == '__main__':
    result = subprocess.run([str(BINARY)], capture_output=True, text=True)
    assert result.returncode != 0 and 'mira --ui web' in result.stderr
    exercise('native')
    exercise('poll', silent=True, terminate=True)
