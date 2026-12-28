base: b41c241
plan | architect | done (plan and layout approved by the owner; task 2: qwen4 gets the rules and tests, not the code)
task 1 | The loop kind gets its own name | implementer (sonnet) | done
task 2 | fat_name | local (qwen4, wrote the function from rules and a test; first try, 45 s) | done
task 3 | The tascam entry of the export record | local (qwen4, exact edits, first try, 60 s) | done
task 8 | Types, Library row and "Last:" text | local (qwen4, exact edits, first try, 48 s) | done
note | flaky test ac6_url_video_and_directory_are_normalized_first (older than this branch): counts raw progress events, a slow upload sends "uploading" twice; failed twice under load, 6 of 6 alone; now counts files | orchestrator | fixed
task 4 | Folders and the target path | implementer (sonnet) | done
task 9 | Frontend state | implementer (sonnet) | done
task 5 | The whole-track kind in the job | implementer (sonnet) | done
task 10 | The pane | implementer (sonnet) | done, except its click positions in gui_export_e2e.rs: moved to task 11
task 6 | Commands, the shared drive and the record | implementer (sonnet) | done
task 7 | Headless acceptance tests | implementer (sonnet) | done
task 11 | GUI test and visual review | implementer (sonnet) | done; export_mp3_and_ogg overflowed by 52 px with a very long folder: orchestrator shortens the folder in the "Last:" lines (two lines at most, whole text as tooltip)
task 12 | Documentation | implementer (sonnet) | done
reviewer | APPROVED, 7 minors: 6 to be fixed, a hanging mount goes to the report | reviewer | done
GUI suite | whole, on 401e42c, three binaries at a time | orchestrator | done (88 of 88)
fix round 1 | six review minors (fat_name shorter, drive line after an unplug, long names and emoji in "Last:", "/" in the record, log kind) | implementer (sonnet) | done
flaky test | acceptance_server_levels read the server log before its last line had arrived (older than this branch); it now waits for it | orchestrator | done
tester | all 12 criteria pass, no defects; 5 tests added, 3 extended | tester | done
report | gui-export-tascam.report.md | orchestrator | done
