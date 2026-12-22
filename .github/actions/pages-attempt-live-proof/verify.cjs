const assert = require('node:assert/strict');
const path = require('node:path');
const { getArtifactMetadata } = require(path.join(
  process.env.GITHUB_WORKSPACE, 'deploy-pages-v5', 'src', 'internal', 'api-client.js',
));

async function verify() {
  const attempt = Number(process.env.GITHUB_RUN_ATTEMPT);
  const publisher = Number(process.env.PUBLISH_ATTEMPT);
  assert.ok([1, 2, 3].includes(attempt));
  assert.equal(publisher, attempt === 2 ? 1 : attempt);
  assert.equal(process.env.ARTIFACT_NAME, `github-pages-${publisher}`);

  const artifact = await getArtifactMetadata({ artifactName: process.env.ARTIFACT_NAME });
  assert.equal(artifact.name, process.env.ARTIFACT_NAME);
  assert.ok(artifact.id);
  if (attempt === 3) {
    const previous = await getArtifactMetadata({ artifactName: 'github-pages-1' });
    assert.notEqual(artifact.id, previous.id);
    console.log(`Retained first attempt artifact: ${previous.id}`);
  }
  console.log(`Run attempt ${attempt} selected ${artifact.name} (${artifact.id}) from publisher attempt ${publisher}`);
  if (attempt === 1) {
    throw new Error('Intentional diagnostic interruption after the first upload and selection');
  }
}

verify().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
