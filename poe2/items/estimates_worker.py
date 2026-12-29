"""Runs in the Python environment of the estimates, not in the one of this project; started by estimates.py.

Usage: python -I estimates_worker.py SOURCE MODELS   reads a JSON list of item texts, writes a line "RESULT [number or null, ...]"
The model files are pickles, which can run any code when they are read. Only the few classes that a price model needs are allowed here.
"""
import json, os, sys, warnings

ALLOWED = {("builtins", "bytearray"), ("numpy", "dtype"), ("numpy", "ndarray"), ("numpy._core.multiarray", "_reconstruct"),
           ("numpy._core.multiarray", "scalar"), ("sklearn.pipeline", "Pipeline"), ("sklearn.preprocessing._data", "StandardScaler"),
           ("xgboost.core", "Booster"), ("xgboost.sklearn", "XGBRegressor")}


def main():
    source, models = sys.argv[1:3]
    os.environ["STASHSAGE_SUPER_MODELS_DIR"] = models
    sys.path.append(source)
    warnings.filterwarnings("ignore")
    texts = json.loads(sys.stdin.buffer.read().decode("utf-8"))
    from poe2trade.utils import ml_super_utils
    from poe2trade.utils.gui_utils import call_super_prepared, prepare_item_features

    def find_class(self, module, name):
        if name == "ClippedRegressor" and module.endswith(".utils.train_utils"):
            return ml_super_utils.ClippedRegressor
        if (module, name) not in ALLOWED:
            raise ValueError("a model file asks for %s.%s" % (module, name))
        return super(ml_super_utils._CompatUnpickler, self).find_class(module, name)

    ml_super_utils._CompatUnpickler.find_class = find_class
    prices = []
    for text in texts:
        try:
            found = call_super_prepared(prepare_item_features(text))
            prices.append(float(found["predictions"]["xgb"]) if found else None)
        except Exception as error:  # one item that it cannot read must not cost the others
            print("%s: %s" % (type(error).__name__, error), file=sys.stderr)
            prices.append(None)
    print("RESULT " + json.dumps(prices))


if __name__ == "__main__":
    main()
