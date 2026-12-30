# Runs `flash_pico` of pico.cfg in the Pi's own OpenOCD, with a pretend flash chip, which loses its power after
# each step in turn. Needs the folder with the program in FOLDER.

rename shutdown end_openocd

# What each part of the chip holds: old, nothing, half of the new program, or all of it.
proc put {part what} {
    global chip left
    if {$left == 0} {
        # Nothing reaches the chip any more.
        return -code error "cut off"
    }
    incr left -1
    set chip($part) $what
}

proc init {} {
    if {$::unplugged} { return -code error "Error connecting DP: cannot read IDR" }
}
proc rp2350.cm0 {args} {}
proc reset {how} {}
proc shutdown {{how fine}} { set ::ended $how }
proc verify_image {file address kind} {
    global chip
    set part [expr {$address == 0x10000000 ? "start" : "rest"}]
    if {$chip($part) != "new"} { return -code error "$part differs" }
}
proc flash {what args} {
    switch $what {
        erase_address {
            if {$args != [list pad 0x10000000 [expr {512 + [file size $::folder/pico-rest.bin]}]]} { error "erases $args" }
            put start nothing
            put rest nothing
        }
        write_image {
            lassign $args file address kind
            set part [expr {$address == 0x10000000 ? "start" : "rest"}]
            if {$address != 0x10000000 && $address != 0x10000200} { error "writes to $address" }
            if {$::chip($part) != "nothing"} { error "writes to a part that isn't erased" }
            put $part half
            put $part new
        }
    }
}

proc check {what ok} {
    if {!$ok} {
        puts "FAILED: $what"
        end_openocd error
    }
}

set folder $env(FOLDER)
set unplugged 0
foreach before {old nothing half} {
    for {set steps 0} {$steps < 7} {incr steps} {
        array set chip [list start $before rest $before]
        set left $steps
        flash_pico $folder
        # The chip runs whatever has a whole start.
        check "after $steps steps on $before, half a program would run" \
            [expr {$chip(start) in {nothing half} || $chip(start) == $chip(rest)}]
        check "after $steps steps on $before, it said $ended" [expr {($ended == "fine") == ($steps >= 6)}]
        # The next try puts it right.
        set left 100
        flash_pico $folder
        check "the try after that ended in $chip(start), $chip(rest)" \
            [expr {$chip(start) == "new" && $chip(rest) == "new" && $ended == "fine"}]
        # And then there is nothing left to do.
        set left 0
        flash_pico $folder
        check "it wrote what was there already" [expr {$ended == "fine"}]
    }
}
set unplugged 1
check "a missing Pico counts as reached" [catch {flash_pico $folder}]
puts "Whenever it was cut off, no half program would have run."
end_openocd
