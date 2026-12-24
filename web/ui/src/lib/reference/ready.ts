const REPOSITORY = 'https://github.com/zatevakhin/memi';

/**
 * Where the ready-made packages are, as they were when this memi was built, so that they fit it. A build with
 * local changes (`abcd123-dirty`) has the commit it started from; one that names no commit gets the newest files.
 */
export function readyMade(build?: string) {
  const commit = build?.match(/^([0-9a-f]{7,40})(-dirty)?$/)?.[1];
  return `${REPOSITORY}/tree/${commit ?? 'main'}/docs/packages`;
}
