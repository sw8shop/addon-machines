# The size and the use of this machine, one `key value` line each, from programs of the system only.
# It runs with sh on this computer and over ssh on the others, so it is plain POSIX sh.
case $(uname -s) in
Darwin)
    echo "memory_total $(sysctl -n hw.memsize)"
    vm_stat | awk '/page size of/ { size = $8 }
        /^Pages (active|wired down|occupied by compressor):/ { pages += $NF }
        END { printf "memory_used %.0f\n", pages * size }'
    cores=$(sysctl -n hw.ncpu)
    echo "cores $cores"
    ps -A -o %cpu= | awk -v cores="$cores" '{ use += $1 } END { printf "cpu_use %.0f\n", use / cores }'
    # Apple GPUs share the memory of the machine, so only their use counts.
    ioreg -r -d 1 -w 0 -c IOAccelerator | awk '
        function flush() { if (name != "") print "gpu", use, "- -", name; name = ""; use = "-" }
        /\+-o / { flush() }
        match($0, /"model" = "[^"]*"/) { name = substr($0, RSTART + 11, RLENGTH - 12) }
        match($0, /"Device Utilization %"=[0-9]+/) { use = substr($0, RSTART + 23, RLENGTH - 23) }
        END { flush() }'
    ;;
Linux)
    awk '/^MemTotal:/ { total = $2 } /^MemAvailable:/ { free = $2 }
        END { printf "memory_total %.0f\nmemory_used %.0f\n", total * 1024, (total - free) * 1024 }' /proc/meminfo
    echo "cores $(getconf _NPROCESSORS_ONLN)"
    # The busy and the idle time of all processors, one second apart.
    times() { awk '/^cpu / { print $2 + $3 + $4 + $7 + $8 + $9, $5 + $6 }' /proc/stat; }
    set -- $(times)
    sleep 1
    set -- "$@" $(times)
    echo "cpu_use $((100 * ($3 - $1) / ($3 - $1 + $4 - $2)))"
    # Only NVIDIA. An AMD GPU needs rocm-smi.
    if command -v nvidia-smi >/dev/null 2>&1; then
        nvidia-smi --query-gpu=utilization.gpu,memory.total,memory.used,name --format=csv,noheader,nounits |
            awk -F', ' '{ printf "gpu %s %.0f %.0f %s\n", $1, $2 * 1048576, $3 * 1048576, $4 }'
    fi
    ;;
esac
# Total minus free, because other volumes can share the space.
df -kP "$HOME" | awk 'NR == 2 { printf "disk_total %.0f\ndisk_used %.0f\n", $2 * 1024, ($2 - $4) * 1024 }'
