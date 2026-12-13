import json
import os
import re
import subprocess
import urllib.request
from pathlib import Path


def package_version(manifest):
    match = re.search(r'^version\s*=\s*"(\d+\.\d+\.\d+)"', manifest, re.MULTILINE)
    if not match:
        raise ValueError("Package version was not found in Cargo.toml.")
    return match[1]


def development_number(runs, version, run_number, version_at):
    versions = {}
    number = 0
    for run in runs:
        if run["run_number"] > run_number or run.get("display_title") != "Development build":
            continue
        commit = run["head_sha"]
        if commit not in versions:
            versions[commit] = version_at(commit)
        if versions[commit] == version:
            number += 1
    if number == 0:
        raise ValueError("The current development run was not found in the workflow history.")
    return number


def version_at(commit):
    if not re.fullmatch(r"[0-9a-f]{40,64}", commit):
        raise ValueError("Invalid commit identifier in workflow history.")
    result = subprocess.run(["git", "show", f"{commit}:Cargo.toml"], text=True, capture_output=True)
    if result.returncode:
        subprocess.run(["git", "fetch", "--depth=1", "origin", commit], check=True, capture_output=True)
        result = subprocess.run(["git", "show", f"{commit}:Cargo.toml"], text=True, capture_output=True, check=True)
    return package_version(result.stdout)


def workflow_runs():
    repository = os.environ["GITHUB_REPOSITORY"]
    token = os.environ["GH_TOKEN"]
    page = 1
    while True:
        url = f"https://api.github.com/repos/{repository}/actions/workflows/build.yml/runs?per_page=100&page={page}"
        request = urllib.request.Request(url, headers={
            "Authorization": f"Bearer {token}",
            "Accept": "application/vnd.github+json",
            "User-Agent": "GimpPaletteConverter-build",
        })
        with urllib.request.urlopen(request, timeout=30) as response:
            runs = json.load(response)["workflow_runs"]
        yield from runs
        if len(runs) < 100:
            return
        page += 1


def main():
    version = package_version(Path("Cargo.toml").read_text(encoding="utf-8"))
    release = os.environ["GPC_BUILD_CHANNEL"] == "release"
    number = 0 if release else development_number(
        workflow_runs(), version, int(os.environ["GITHUB_RUN_NUMBER"]), version_at
    )
    label = f"v{version}" if release else f"v{version}-dev.{number}"
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write(f"version={version}\nnumber={number}\nlabel={label}\n")
    print(label)


if __name__ == "__main__":
    main()
