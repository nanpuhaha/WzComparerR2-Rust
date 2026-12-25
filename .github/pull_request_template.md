## Why

What user behavior or repository rule does this change affect?

## Verification

Record the commands, observed results, and evidence links. Include any checks you could not run.

## Review checklist

Delete the lines that do not apply.

- [ ] External length/count fields are bounds-checked before allocation or
      whole-input reads, with a rejection test.
- [ ] Bad input fails visibly; nothing is silently truncated, skipped, or
      replaced with a default.
- [ ] No state is mirrored in two structures, and no display name or string
      key stands in for identity where duplicates can collide.
- [ ] Placeholder or sentinel values cannot reach XML, search results, file
      names, or other output.
- [ ] Cancellation leaves no orphaned worker or half-written file, and a
      cancelled run cannot overwrite its replacement.
- [ ] Tests cover rejection, boundary, and cancellation paths, not only the
      success path.

## Compatibility and review

For changes that affect format handling or user-visible output, record the separate Kagamia and seotbeo results. Link to each new or changed difference and identify the behavior that needs a reviewer decision.

For dependency boundary exceptions, name the dependent crate, dependency, and reason for the exception.
