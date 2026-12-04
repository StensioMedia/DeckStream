"""Validate the public tree or export source without local Git history."""
import argparse

from public_release import check_public_files, source_package


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="validate without creating a ZIP")
    args = parser.parse_args()
    if args.check:
        print(f"Public file check passed ({len(check_public_files())} files).")
    else:
        source_package()


if __name__ == "__main__":
    main()
