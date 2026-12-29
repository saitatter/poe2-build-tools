"""Your sales from the history of the trade site, read with a login of the app's own.

You log in once, on the real page in a small window. The login stays in data/site_session, as in a browser; this program never reads
the cookies or the password, and lets the page itself send the request. The address (api/trade2/history) is not official: the site can
close it at any time. It allows about 15 requests in 3 hours and locks the history for an hour after more; at most 8 are made.
"""
import json, os, shutil, time

from PyQt6.QtCore import QObject, QTimer, QUrl, pyqtSignal
from PyQt6.QtWidgets import QVBoxLayout, QWidget

from poe2.core import config
from poe2.items import stash_jobs

FOLDER = os.path.join(config.ROOT, "data", "site_session")
STATE = os.path.join(config.ROOT, "data", "sales_history.json")
LAST = os.path.join(config.ROOT, "data", "sales_history_last.json")  # the last answer, to look into when it could not be recorded
SITE = "https://www.pathofexile.com"
EVERY = 30 * 60              # seconds between two readings on its own
MOST, SPAN = 8, 3 * 3600     # requests in this time, also when the button is pressed
LOCKED = 3600                # when the site refuses without saying for how long
# where a login may lead: the engine is older than a current browser, so it is not for visiting other pages
HOSTS = ("pathofexile.com", "steamcommunity.com", "steampowered.com", "epicgames.com", "sonyentertainmentnetwork.com", "playstation.com",
         "live.com", "xbox.com", "microsoftonline.com")
MISSING = "Reading sales needs one more package: python -m pip install PyQt6-WebEngine"
FETCH = """window.answer = null;
fetch(%s, {credentials: "include", headers: {Accept: "application/json"}}).then(async r => {
  window.answer = JSON.stringify({status: r.status, wait: r.headers.get("Retry-After"), body: await r.text()});
}).catch(e => { window.answer = JSON.stringify({status: 0, body: String(e)}); }); 1"""
SIGNED = """!!document.querySelector('a[href*="/logout"], form[action*="/logout"]')"""


def allowed(host):
    return any(host == name or host.endswith("." + name) for name in HOSTS)


class Session(QObject):
    """said(words): what to tell the user; read(answer): the history arrived"""
    said, read = pyqtSignal(str), pyqtSignal(dict)

    def __init__(self, parent=None, now=time.time):
        super().__init__(parent)
        self.now, self.profile, self.page, self.window, self.busy = now, None, None, None, False
        self.state = stash_jobs.Market._load(STATE)
        self.words = ""
        self.clock = QTimer(self)
        self.clock.timeout.connect(self.due)

    # -- when it may ask
    def logged_in(self):
        return bool(self.state.get("login"))

    def keep(self, **news):
        self.state.update(news)
        stash_jobs._write(STATE, self.state)

    def wait(self):
        """Seconds until the next request is allowed."""
        now = self.now()
        asked = [t for t in self.state.get("asked", []) if t > now - SPAN]
        return max(0, self.state.get("until", 0) - now, asked[-MOST] + SPAN - now if len(asked) >= MOST else 0)

    def begin(self):
        """Reads on its own from now on, while the app is open."""
        self.clock.start(60 * 1000)
        self.due()

    def due(self):
        if self.logged_in() and not self.busy and not self.window and not self.wait() and self.now() - max(self.state.get("asked", [0])) >= EVERY:
            self.ask()

    def tell(self, words):
        self.words = words
        self.said.emit(words)

    # -- the browser inside
    def open(self):
        """The profile, made when it is first needed; False when the package is missing."""
        if self.profile:
            return True
        try:
            from PyQt6.QtWebEngineCore import QWebEnginePage, QWebEngineProfile
        except ImportError:
            self.tell(MISSING)
            return False
        self.profile = QWebEngineProfile("poe2-tools", self)
        self.profile.setPersistentStoragePath(FOLDER)
        self.profile.setCachePath(os.path.join(FOLDER, "cache"))
        self.profile.setPersistentCookiesPolicy(QWebEngineProfile.PersistentCookiesPolicy.ForcePersistentCookies)
        session = self

        class Page(QWebEnginePage):
            def acceptNavigationRequest(self, url, kind, main):
                fine = not main or url.scheme() == "https" and allowed(url.host()) or url.scheme() == "about"
                if not fine:
                    session.tell("not opened, only the login pages are: " + url.host())
                return fine

            def createWindow(self, kind):
                return self  # a login that opens a window of its own goes on in this one

            def javaScriptConsoleMessage(self, *_):
                pass

        self.page_class = Page
        return True

    def login(self):
        if self.window:
            return self.window.activateWindow()
        if not self.open():
            return
        from PyQt6.QtWebEngineWidgets import QWebEngineView
        self.window = window = QWidget()
        window.setWindowTitle("Log in to pathofexile.com")
        window.resize(1000, 820)
        inside = QVBoxLayout(window)
        inside.setContentsMargins(0, 0, 0, 0)
        view = QWebEngineView()
        page = self.page_class(self.profile, view)
        view.setPage(page)
        inside.addWidget(view)
        page.urlChanged.connect(lambda url: window.setWindowTitle("%s://%s   -   log in, then this window closes" % (url.scheme(), url.host())))

        def loaded(_):
            address = page.url()
            if address.host().endswith("pathofexile.com") and not address.path().startswith("/login"):
                page.runJavaScript(SIGNED, lambda signed: signed and self.window is window and window.close())

        def closed(event):
            event.accept()
            self.window = None
            page.deleteLater()
            QTimer.singleShot(0, self.ask)  # the answer shows whether the login worked

        page.loadFinished.connect(loaded)
        window.closeEvent = closed
        page.load(QUrl(SITE + "/login"))
        window.show()

    def logout(self):
        self.keep(login=False)
        if self.profile:
            self.profile.cookieStore().deleteAllCookies()
        else:
            shutil.rmtree(FOLDER, ignore_errors=True)
        self.tell("logged out; the recorded sales stay")

    def ask(self):
        """One reading of the history. Its answer comes through read, or as words."""
        if self.busy:
            return
        wait = self.wait()
        if wait:
            return self.tell("the site allows the next reading in %s" % stash_jobs.clock(wait))
        if not self.open():
            return
        self.busy = True
        self.tell("reading your sales...")
        league = stash_jobs.settings().get("league") or config.LEAGUE
        self.page = page = self.page_class(self.profile, self)
        look, end = QTimer(page), self.now() + 60

        def ready(_):
            if look.isActive():
                return
            self.keep(asked=[t for t in self.state.get("asked", []) if t > self.now() - SPAN] + [self.now()])
            address = "/api/trade2/history/poe2/" + bytes(QUrl.toPercentEncoding(league)).decode("ascii")
            page.runJavaScript(FETCH % json.dumps(address))
            look.start(250)

        def polled(text):
            if self.page is not page:
                return
            if text or self.now() > end:
                finish(json.loads(text) if text else {"status": 0, "body": "no answer"})

        def finish(answer):
            look.stop()
            self.page, self.busy = None, False
            page.deleteLater()
            self.take(answer)

        look.timeout.connect(lambda: page.runJavaScript("window.answer", polled))
        page.loadFinished.connect(ready)
        page.load(QUrl(SITE + "/robots.txt"))  # a small page of the site, so that the request comes from the site itself
        QTimer.singleShot(60000, lambda: self.page is page and finish({"status": 0, "body": "the site did not load"}))

    def take(self, answer):
        """answer: {"status", "body", "wait": Retry-After}"""
        status, body = answer["status"], answer.get("body") or ""
        if status == 429:
            wait = str(answer.get("wait") or "")
            self.keep(until=self.now() + (int(wait) if wait.isdigit() else LOCKED))
            return self.tell("the site locked the history for %s" % stash_jobs.clock(self.wait()))
        if status in (401, 403):
            blocked = "<html" in body[:500].lower()  # a check of the site for browsers, not an answer about the login
            if not blocked:
                self.keep(login=False)
            return self.tell("the site wants to check the browser: press Log in and let its page load" if blocked else "not logged in to pathofexile.com")
        try:
            found = json.loads(body) if status == 200 else None
        except ValueError:
            found = None
        if not isinstance(found, dict) or not isinstance(found.get("result"), list):
            return self.tell("the history could not be read (%s): %s" % (status or "no connection", body[:120]))
        self.keep(login=True, last=self.now())
        self.tell("")  # the page shows that the login worked, whatever happens to the answer
        stash_jobs._write(LAST, found)
        self.read.emit(found)

    def close(self):
        self.clock.stop()
        self.page = None
        if self.window:
            window, self.window = self.window, None
            window.closeEvent = lambda event: event.accept()
            window.close()
