from importlib.metadata import version, PackageNotFoundError

try:
    VERSION = version("tramitedoc-agent")
except PackageNotFoundError:
    VERSION = "0.0.0"
