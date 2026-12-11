`write_report` writes one line `id,name,score` per row to any `Write`. It is correct, but it hands the writer
five small pieces per row. To a file or a socket that is five system calls per row, and a hundred thousand
rows take longer in the kernel than in your code.

Make the number of `write` calls to the underlying writer at most one per 4 KiB written, plus two. Do not
change the bytes. If the writer fails, the function must return that error, even when the whole report fits
in the buffer and the failure only shows when it is flushed.
