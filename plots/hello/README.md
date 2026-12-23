# Inspect routed values from a local Play

From the repository root, choose a new destination and a byte ceiling for
the additional kernel storage.

```sh
conduit run plots/hello/main.conduit --artifacts hello-evidence --routed-bytes 16777216
conduit inspect hello-evidence/routes.json
```

Only request capture when authorized to read the entire Source and all
routed values. The JSON includes private Source and payload bytes. The
inspector prints route metadata and lengths. It checks the inventory digest,
Source, Plan, Play, producer, Cord or output Fore, carried Kind, track,
extent and kernel Sign order. The digest detects changes without proving who
produced the file. Sequence numbers belong to the kernel within this Play.

The storage ceiling covers the preallocated route slots and their metadata.
A short reservation refuses before Play. The post-Play JSON file has a
separate 8 MiB limit. A publication error does not undo execution. A reported
Sign retention gap means earlier transient events were evicted.

This capture path accepts one local installed Std fragment with semantic
completion. It excludes remote Lines and stdin Body Plays. Omit
`--routed-bytes` to keep the usual Plan, Play and Sign files alone.
