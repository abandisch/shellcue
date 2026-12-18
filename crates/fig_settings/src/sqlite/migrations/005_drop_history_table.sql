-- ShellCue keeps no command history; secure_delete zeroes the freed pages.
PRAGMA secure_delete = ON;
DROP TABLE IF EXISTS history;
