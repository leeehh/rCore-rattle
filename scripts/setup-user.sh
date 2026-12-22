#!/bin/sh
# Prepare the independent user programs shared by rCore chapters 2–8.
set -eu
CDPATH='' cd "$(dirname "$0")/.."

# main and chapters 1 and 9 do not carry the user patch.
patch=$(mktemp)
trap 'rm -f "$patch"' EXIT
if [ -f scripts/user-nightly.patch ]; then
    cat scripts/user-nightly.patch > "$patch"
elif ! git show ch2-rattle:scripts/user-nightly.patch > "$patch" 2>/dev/null &&
     ! git show origin/ch2-rattle:scripts/user-nightly.patch > "$patch" 2>/dev/null; then
    echo '找不到 scripts/user-nightly.patch，请先获取 rCore 的 ch2-rattle 分支。' >&2
    exit 1
fi

if [ ! -e user ] && [ ! -L user ]; then
    git clone https://github.com/LearningOS/rCore-Tutorial-Test.git user
elif [ -L user ] || [ ! -e user/.git ]; then
    echo 'user/ 已存在，请确认它是独立的 Git 工作区且不是符号链接。已保留原路径。' >&2
    exit 1
fi

if git -C user apply --reverse --check < "$patch" 2>/dev/null; then
    echo 'user/ 已应用 nightly 补丁，跳过。'
elif git -C user apply < "$patch"; then
    echo '已为 user/ 应用 nightly 补丁。'
else
    echo '补丁无法完整应用。请检查 user/ 的源码与本地改动，脚本没有覆盖或重置文件。' >&2
    exit 1
fi

# sigprocmask takes a bit set. kill takes the signal number itself.
if git -C user apply --reverse --check < scripts/user-ch7.patch 2>/dev/null; then
    echo 'user/ 已应用第七章信号测试补丁，跳过。'
elif git -C user apply < scripts/user-ch7.patch; then
    echo '已修正 ch7b_sig_tests 的信号编号和跨进程发送时序。'
else
    echo '第七章信号测试补丁无法应用，请检查 user/src/bin/ch7b_sig_tests.rs。' >&2
    exit 1
fi
