#!/bin/sh
# Installs Flowt on Linux or a Mac, for you alone:
#
#     curl -fsSL https://raw.githubusercontent.com/ahutlet/flowt/main/install.sh | sh
#
# It puts everything in ~/.flowt, and a link to the program in ~/.local/bin. It
# never asks for a password. To remove Flowt, delete both.
#
# FLOWT_HOME is another folder, and FLOWT_VERSION another version, like v0.1.0.
set -eu

home=${FLOWT_HOME:-$HOME/.flowt}
links=$HOME/.local/bin
site=https://github.com/ahutlet/flowt/releases
if [ -n "${FLOWT_DOWNLOAD:-}" ]; then
    # Another place with the same files, for the tests.
    from=$FLOWT_DOWNLOAD
elif [ -n "${FLOWT_VERSION:-}" ]; then
    from=$site/download/$FLOWT_VERSION
else
    from=$site/latest/download
fi

stop() {
    echo "$1" >&2
    exit 1
}

has() {
    command -v "$1" > /dev/null 2>&1
}

case $(uname -s) in
    Linux) system=linux ;;
    Darwin) system=macos ;;
    *) stop "Flowt works on Linux and on a Mac. On Windows, use it inside WSL." ;;
esac
case $(uname -m) in
    x86_64 | amd64) machine=x86-64 ;;
    aarch64 | arm64) machine=arm64 ;;
    *) stop "There is no ready-made Flowt for this kind of computer ($(uname -m)). You can build it: https://github.com/ahutlet/flowt#building" ;;
esac
name=flowt-$system-$machine.tar.gz

if has curl; then
    get() { curl -fsSL "$1" -o "$2"; }
elif has wget; then
    get() { wget -q "$1" -O "$2"; }
else
    stop "This needs curl or wget to download Flowt."
fi
if has sha256sum; then
    sum() { sha256sum "$1"; }
elif has shasum; then
    sum() { shasum -a 256 "$1"; }
else
    stop "This needs sha256sum or shasum to check the download."
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM

echo "Downloading Flowt for $system, $machine."
get "$from/$name" "$work/$name" || stop "The download didn't work: $from/$name"
get "$from/SHA256SUMS" "$work/SHA256SUMS" || stop "The download didn't work: $from/SHA256SUMS"
wanted=$(grep " $name\$" "$work/SHA256SUMS" | cut -d ' ' -f 1)
found=$(sum "$work/$name" | cut -d ' ' -f 1)
[ -n "$wanted" ] && [ "$wanted" = "$found" ] || stop "The download is damaged, so nothing was installed. Try again."
tar -xzf "$work/$name" -C "$work"
new=$work/flowt
version=$("$new/bin/flowt" --version) || stop "Flowt doesn't start on this computer."

mkdir -p "$home" "$links"
# Examples that you changed stay, beside the new ones.
if [ -d "$home/examples" ] && ! diff -r "$home/examples" "$new/examples" > /dev/null 2>&1; then
    old=$home/examples-before-$(date +%Y-%m-%d-%H%M%S)
    mv "$home/examples" "$old"
    echo "Your examples are now in $old."
fi
# The compiler finds its library and what programs need to run beside it. Versions before
# 0.5.0 had those inside.
for part in bin library runtime skills examples docs; do
    rm -rf "${home:?}/$part"
    [ ! -e "$new/$part" ] || mv "$new/$part" "$home/$part"
done
cp "$new/LICENSE" "$home/LICENSE"
if [ -e "$links/flowt" ] && [ ! -L "$links/flowt" ]; then
    echo "$links/flowt is something else, so it stays. Start Flowt with $home/bin/flowt."
    command=$home/bin/flowt
else
    ln -sf "$home/bin/flowt" "$links/flowt"
    command=flowt
fi
echo "Installed $version in $home."

if [ "$command" = flowt ]; then
    case ":$PATH:" in
        *":$links:"*) ;;
        *)
            command=$home/bin/flowt
            echo
            case ${SHELL:-} in
                */fish)
                    echo "To start it as \"flowt\", run this once:"
                    echo
                    echo "    fish_add_path ~/.local/bin"
                    ;;
                *)
                    echo "To start it as \"flowt\", add this line to the file your shell reads at its start"
                    echo "(~/.bashrc or ~/.zshrc), and open a new terminal:"
                    echo
                    echo "    export PATH=\"\$HOME/.local/bin:\$PATH\""
                    ;;
            esac
            ;;
    esac
fi

echo
# On a new Mac there is a clang that only offers to install the real one.
if clang --version > /dev/null 2>&1; then
    said=$(clang --version | head -n 1)
    number=$(echo "$said" | sed -n 's/.*version \([0-9][0-9.]*\).*/\1/p')
    case $said in
        Apple*) ;;
        *)
            if [ "${number%%.*}" -lt 18 ] 2> /dev/null; then
                echo "Your clang is version $number, and Flowt is tested with 18 and newer."
                echo
            fi
            case $number in
                23.1.[0-7])
                    echo "clang $number can get a division by zero wrong. 23.1.8 has that fixed."
                    echo
                    ;;
            esac
            ;;
    esac
    echo "Play chess against a program in Flowt:"
else
    echo "One thing is missing: Flowt uses clang to build programs. Install it with"
    echo
    if [ "$system" = macos ]; then
        echo "    xcode-select --install"
    elif has apt-get; then
        echo "    sudo apt install clang"
    elif has dnf; then
        echo "    sudo dnf install clang"
    elif has pacman; then
        echo "    sudo pacman -S clang"
    elif has zypper; then
        echo "    sudo zypper install clang"
    elif has apk; then
        echo "    sudo apk add clang build-base"
    else
        echo "    the package called \"clang\" of your system"
    fi
    echo
    echo "Then play chess against a program in Flowt:"
fi
echo
echo "    cd $home"
echo "    $command run examples/chess/chess.flowt"
echo
echo "and open http://localhost:8090 in a browser."

# 0.1.0 doesn't have this yet.
if "$home/bin/flowt" --help 2>&1 | grep -q "^ *skills "; then
    echo
    echo "To teach your agents Flowt:"
    echo
    echo "    $command skills"
fi
