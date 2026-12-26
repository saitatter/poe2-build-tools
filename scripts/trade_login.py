"""Trade site requests with the login made in Path of Building, sent by PoB's own code inside the headless engine.

With a login the site accepts bigger queries, so one search by total value replaces several. Rate limits stay: market.py
paces these requests like all others. The token stays in PoB's settings file and in the request; it is never printed.
Read-only: only searches and downloads of listings are possible (see the address check in pob_trade.lua).
"""
import os, tempfile
from email.message import Message

from market import MarketError
from pob_engine import PobError
from pob_sync import login

HERE = os.path.dirname(os.path.abspath(__file__))


class Login:
    def __init__(self, engine, xml):
        self.engine, self.xml = engine, xml

    def send(self, url, body=None):
        """(status, headers about rate limits, reply)"""
        headers, status = Message(), 0
        with tempfile.TemporaryDirectory(prefix="trade_") as folder:
            path = os.path.join(folder, "reply.json")
            try:
                with login() as args:
                    text = self.engine.run(os.path.join(HERE, "pob_trade.lua"), self.xml,
                                           dict(args, url=url, body=body, out=path.replace("\\", "/")))
            except PobError as error:
                raise MarketError("PoB login: %s" % error)
            for line in text.splitlines():
                kind, _, rest = line.partition("\t")
                if kind == "status":
                    status = int(rest)
                elif kind == "header":
                    name, _, value = rest.partition("\t")
                    headers[name] = value
            with open(path, "rb") as f:
                return status, headers, f.read()
