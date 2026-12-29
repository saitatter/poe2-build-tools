"""Path of Building in a program of its own, for work that mostly waits.

The engine takes 340 MB when it is loaded, more with every item, and gives nothing back. Pricing waits hours for the trade site, so
Worker starts the engine for a question, about 2 seconds, and ends it with rest() before a long wait. It has run() like Engine.
"""
import os, pickle, subprocess, sys

from poe2.core import config
from poe2.core.pob_engine import INSTALL, Engine, PobError

LONG = 20  # seconds of waiting from which it pays to start the engine again afterwards


class Worker:
    def __init__(self, install=INSTALL):
        if not os.path.isfile(os.path.join(install, "lua51.dll")):  # said at once, as Engine does
            raise PobError("Path of Building not found in " + install)
        self.process = None

    def run(self, script, xml, args=None):
        if not self.process or self.process.poll() is not None:
            self.rest()
            self.process = subprocess.Popen([sys.executable, "-m", "poe2.core.pob_worker"], cwd=config.ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                            stderr=subprocess.DEVNULL, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        try:
            pickle.dump((script, xml, args), self.process.stdin)
            self.process.stdin.flush()
            fine, text = pickle.load(self.process.stdout)
        except (OSError, EOFError, pickle.UnpicklingError):
            self.rest()
            raise PobError("Path of Building ended while it worked on " + script)
        if not fine:
            raise PobError(text)
        return text

    def rest(self, seconds=LONG):
        """Gives the memory back, when the wait that follows is long enough."""
        if self.process and seconds >= LONG:
            process, self.process = self.process, None
            process.kill()  # leaving the Lua state in good order can crash; nothing is left to save
            process.stdin.close()
            process.stdout.close()
            process.wait()


def main():
    asked, answers = sys.stdin.buffer, os.fdopen(os.dup(1), "wb")
    os.dup2(2, 1)  # what the engine prints must not get between the answers
    engine = None
    while True:
        try:
            script, xml, args = pickle.load(asked)
        except EOFError:  # the program that asked has ended
            os._exit(0)
        try:
            engine = engine or Engine()
            answer = True, engine.run(script, xml, args)
        except Exception as error:
            answer = False, str(error)
        pickle.dump(answer, answers)
        answers.flush()


if __name__ == "__main__":
    main()
