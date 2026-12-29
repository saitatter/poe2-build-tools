"""Makes the commit and the tag of a release. The Release workflow builds and publishes what a tag names.

Usage: python tools/release.py            shows the version and its notes; nothing is changed
       python tools/release.py --push     commits and tags them, and sends both to GitHub
       python tools/release.py --notes v1.2.3     prints the notes of a version from CHANGELOG.md
It needs `python -m pip install python-semantic-release==10.7.0`, your own login for git, and gh. No token is stored on GitHub.
"""
import argparse, os, re, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def run(*command, folder=ROOT, **more):
    done = subprocess.run(command, cwd=folder, stdout=subprocess.PIPE, encoding="utf-8", **more)
    if done.returncode:
        sys.exit("failed: " + " ".join(command))
    return done.stdout.strip()


def notes(changelog, tag):
    """What CHANGELOG.md says about this version, each entry on one line, because GitHub shows line breaks."""
    found = re.search(r"^## %s(?: [^\n]*)?\n(.*?)(?=^## |\Z)" % re.escape(tag), changelog, flags=re.M | re.S)
    if not found or not found.group(1).strip():
        raise ValueError("CHANGELOG.md has nothing about %s" % tag)
    return re.sub(r"\n {2,}(?![-*] )", " ", found.group(1).strip()) + "\n"


def changelog(folder=ROOT):
    with open(os.path.join(folder, "CHANGELOG.md"), encoding="utf-8") as f:
        return f.read()


def ready():
    """Stops unless this is what is on GitHub and its checks passed there."""
    if run("git", "status", "--porcelain"):
        sys.exit("there are changes that are not committed")
    if run("git", "branch", "--show-current") != "main":
        sys.exit("releases are made on main")
    run("git", "fetch", "--quiet", "--tags", "origin", "main")
    here = run("git", "rev-parse", "HEAD")
    if here != run("git", "rev-parse", "origin/main"):
        sys.exit("main is not the same as on GitHub: pull or push first")
    checks = run("gh", "run", "list", "--commit", here, "--json", "workflowName,conclusion", "--jq", '.[] | .workflowName + "=" + .conclusion').splitlines()
    if "Tests=success" not in checks or any(line.split("=")[1] not in ("success", "skipped") for line in checks):
        sys.exit("the checks of this commit on GitHub did not all pass: " + (", ".join(checks) or "none ran"))


def prepare(folder):
    """The commit and the tag of the next version in this clone, or None when no commit asks for a release."""
    author = "%s <%s>" % (run("git", "config", "user.name"), run("git", "config", "user.email"))
    known = dict(os.environ, GIT_COMMIT_AUTHOR=author, PYTHONUTF8="1", GH_TOKEN=os.environ.get("GH_TOKEN") or "unused")
    before = run("git", "rev-parse", "HEAD", folder=folder)
    run(sys.executable, "-m", "semantic_release", "version", "--no-push", "--no-vcs-release", folder=folder, env=known)
    tag = run("git", "tag", "--points-at", "HEAD", folder=folder)
    return tag if run("git", "rev-parse", "HEAD", folder=folder) != before else None


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--push", action="store_true")
    options.add_argument("--notes", metavar="TAG")
    args = options.parse_args()
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    if args.notes:
        return print(notes(changelog(), args.notes), end="")
    ready()
    with tempfile.TemporaryDirectory() as folder:  # made in a clone, so that a failure leaves nothing here
        clone, address = os.path.join(folder, "clone"), run("git", "remote", "get-url", "origin")
        run("git", "clone", "--quiet", ROOT, clone)
        run("git", "remote", "set-url", "origin", address, folder=clone)
        for name in ("user.name", "user.email"):
            run("git", "config", name, run("git", "config", name), folder=clone)
        tag = prepare(clone)
        if not tag:
            sys.exit("no commit since the last release asks for a new one")
        print("%s\n\n%s" % (tag, notes(changelog(clone), tag)))
        if not args.push:
            return print("Nothing was changed. Publish it with --push.")
        run("git", "push", "--quiet", "--atomic", "origin", "HEAD:refs/heads/main", "refs/tags/" + tag, folder=clone)
    run("git", "pull", "--quiet", "--ff-only", "--tags", "origin", "main")
    print("Sent. The Release workflow publishes %s when its checks have passed." % tag)


if __name__ == "__main__":
    main()
