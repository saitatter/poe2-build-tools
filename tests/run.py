"""Runs the offline tests at the same time and says which failed.
Usage: python tests/run.py [NAME ...]        without a name all of them; test_engine and test_pob_mcp need Path of Building and are run by name"""
import concurrent.futures, os, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
OFFLINE = ("app", "convert", "expedition", "market", "program", "stash", "stash_scan", "store", "tools", "upgrades", "waystone", "worth")


def one(name):
    began = time.time()
    done = subprocess.run([sys.executable, os.path.join(HERE, "test_%s.py" % name)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return name, done.returncode, done.stdout.decode("utf-8", "replace"), time.time() - began


def main():
    names = sys.argv[1:] or OFFLINE
    failed = []
    with concurrent.futures.ThreadPoolExecutor(max(2, min(len(names), (os.cpu_count() or 2) // 2))) as pool:
        for name, code, said, seconds in pool.map(one, names):
            # a file that ends before its last line did not run every check, whatever its code says
            well = code == 0 and said.rstrip().endswith("0 failure(s)")
            print("%-10s %s  %3d checks  %.0f s" % (name, "passed" if well else "FAILED", said.count("PASS "), seconds), flush=True)
            if not well:
                failed.append(name)
                print("\n".join("    " + line for line in said.splitlines() if not line.startswith("PASS ")))
    sys.exit("failed: " + ", ".join(failed) if failed else 0)


if __name__ == "__main__":
    main()
