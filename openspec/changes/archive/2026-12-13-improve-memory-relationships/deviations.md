# Deviations

None.

Review (tasks 1.1-2.3): no plan deviation found. The coder's first e2e log
stopped at 24/45 because the shell timed out, not because a test failed; the
rerun passed 45/45. In the review environment `map_labels_screenshots` fails
the same way on the base commit a70393d and on this change, which does not
touch `web/ui`. It is a pre-existing environment issue, not a deviation.
