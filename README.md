# gbos86-winbuilder
[Experimental] Native Windows Rust (egui) builder for assembling bootable gbOS86 raw disk images (.img). Streams and extracts required partitions from recovery archives, fetches upstream kernel modules, firmware, and busybox assets from linuxkid473/gbos-x86, and builds GPT/super partition layouts natively on Windows without Docker or Linux.
