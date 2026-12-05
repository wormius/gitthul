import { useCallback, useEffect, useMemo, useRef } from 'react';

import { GitErrorPanel } from '@app/GitErrorPanel';
import { usePorts } from '@app/PortsContext';
import { useAsyncData } from '@app/useAsyncData';
import type { Commit, FileHistoryEntry, Sha } from '@core/domain/commit';
import { shortSha } from '@core/domain/commit';
import type { RepoId } from '@core/domain/repository';
import type { GitQuery } from '@core/ports/GitPort';
import type { FileChange } from '@core/domain/status';
import { useCssTokens } from '@design/useCssTokens';
import { useTheme } from '@design/useTheme';
import { useI18n } from '@i18n/useI18n';
import { ContextMenu } from '@ui/ContextMenu';
import { EmptyState } from '@ui/EmptyState';
import { IconButton } from '@ui/IconButton';
import { Skeleton } from '@ui/Skeleton';
import { VirtualList, type VirtualListHandle } from '@ui/VirtualList';
import type { MenuEntry } from '@ui/menuUtils';
import hiddenStyles from '@ui/visuallyHidden.module.css';

import { CommitGraph, type GraphColumn } from './CommitGraph';
import styles from './FileHistoryPanel.module.css';
import { buildGraph } from './graph';
import {
  graphEdgePadding,
  graphNodeForm,
  GRAPH_TOKENS,
  laneCenter,
  resolveGraphMetrics,
  resolveGraphPalette,
} from './graphPaint';
import { commitRowHeight } from './rowHeight';
import { useWorkingStore } from './workingStore';

interface FileHistoryPanelProps {
  repoId: RepoId;
  path: string;
  headSha: Sha | null;
  /** Versión desde la que se abrió el historial; se señala en el grafo. */
  activeSha?: Sha;
  /** Commit cuyo diff usa ahora el visor, si pertenece a este historial. */
  comparisonSha?: Sha;
  /** Al entrar desde búsqueda, abrir una sola vez la versión más reciente. */
  openLatest?: boolean;
  /** El menú del commit de la fila: el mismo que el de la tabla. */
  menuFor: (commit: Commit) => readonly MenuEntry[];
  /** Abre el diff de este archivo en ese commit — CU-19. */
  onOpenDiff: (sha: Sha, path: string) => void;
  onClose: () => void;
}

const SKELETON_ROWS = 8;
const NO_ENTRIES: readonly FileHistoryEntry[] = [];

function isRevision(entry: FileHistoryEntry): boolean {
  return entry.kind === 'change';
}

function CloseIcon() {
  return (
    <svg viewBox="0 0 16 16" fill="none" xmlns="http://www.w3.org/2000/svg">
      <path
        d="M3.5 3.5 12.5 12.5M12.5 3.5 3.5 12.5"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
      />
    </svg>
  );
}

/**
 * El historial de un archivo — CU-19.
 *
 * El grafo de este archivo queda en el panel derecho mientras el mismo visor
 * de diff se usa en el centro. Las aristas dependen del historial; las marcas
 * de selección y del padre real se pintan sobre ese trazado.
 */
export function FileHistoryPanel({
  repoId,
  path,
  headSha,
  activeSha,
  comparisonSha,
  openLatest = false,
  menuFor,
  onOpenDiff,
  onClose,
}: FileHistoryPanelProps) {
  const { t, locale } = useI18n();
  const { git } = usePorts();
  const { settings, resolved } = useTheme();
  const nodeForm = useWorkingStore((state) => state.nodeForm);
  const tokens = useCssTokens(GRAPH_TOKENS);
  const bodyRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<VirtualListHandle>(null);

  const load = useCallback(
    (query: GitQuery) => git.readFileHistory(repoId, path, query),
    [git, path, repoId],
  );
  const data = useAsyncData(load, { resourceKey: JSON.stringify([repoId, headSha, path]) });
  const entries = data.status === 'ready' ? data.data : NO_ENTRIES;
  const revisions = useMemo(() => entries.filter(isRevision), [entries]);
  const latest = revisions[0];
  const selected =
    entries.find(
      (entry) =>
        entry.commit.sha === activeSha && (isRevision(entry) || entry.commit.sha === comparisonSha),
    ) ?? latest;
  const selectedSha = selected?.commit.sha;
  const selectedPath = selected?.path;
  const compared = selectedSha === comparisonSha ? selected : undefined;
  const base = compared?.commit.parents[0];

  const loadChange = useCallback(
    async (query: GitQuery): Promise<FileChange | null> => {
      if (selectedSha === undefined) return null;
      const detail = await git.readCommit(repoId, selectedSha, query);
      return detail.files.find((file) => file.path === selectedPath) ?? null;
    },
    [git, repoId, selectedSha, selectedPath],
  );
  const change = useAsyncData(loadChange, {
    resourceKey: JSON.stringify([repoId, selectedSha, selectedPath]),
  });
  const activeChange = change.status === 'ready' ? change.data : null;

  const layout = useMemo(
    () =>
      buildGraph(
        entries.map(({ commit: { sha }, parentConnections }) => ({
          kind: 'commit',
          key: sha,
          commit: { sha, parents: [...new Set(parentConnections.flat())] },
        })),
      ),
    [entries],
  );
  const rowHeight = commitRowHeight(settings.density, settings.uiFontSize) + settings.uiFontSize;
  const graph = useMemo<GraphColumn>(() => {
    const metrics = resolveGraphMetrics(tokens, rowHeight);
    return {
      layout,
      palette: resolveGraphPalette(tokens),
      metrics,
      width: Math.max(layout.laneCount, 1) * metrics.laneWidth + graphEdgePadding(metrics) * 2,
      form: graphNodeForm(nodeForm, resolved.theme),
    };
  }, [layout, nodeForm, resolved.theme, rowHeight, tokens]);
  const connectorGraph = useMemo<GraphColumn>(
    () => ({
      ...graph,
      form: 'dot',
      metrics: {
        ...graph.metrics,
        rowHeight: commitRowHeight('compact', settings.uiFontSize),
        nodeRadius: graph.metrics.nodeRadius * 0.7,
      },
    }),
    [graph, settings.uiFontSize],
  );
  const graphForEntry = (entry: FileHistoryEntry) => (isRevision(entry) ? graph : connectorGraph);

  const revealedSnapshot = useRef<readonly FileHistoryEntry[] | null>(null);
  useEffect(() => {
    if (entries === revealedSnapshot.current || entries.length === 0 || !listRef.current) return;
    revealedSnapshot.current = entries;
    if (activeSha === undefined) return;
    const index = entries.findIndex(({ commit }) => commit.sha === activeSha);
    if (index >= 0) listRef.current.scrollToIndex(index);
  }, [activeSha, entries]);

  const autoOpened = useRef(false);
  useEffect(() => {
    if (!openLatest) {
      autoOpened.current = false;
      return;
    }
    if (!latest || autoOpened.current) return;
    autoOpened.current = true;
    // openDiff consumes openLatest and records the selected revision in history.
    onOpenDiff(latest.commit.sha, latest.path);
  }, [latest, onOpenDiff, openLatest]);

  const dateFormat = useMemo(
    () => new Intl.DateTimeFormat(locale, { dateStyle: 'medium' }),
    [locale],
  );

  return (
    <section
      className={styles.panel}
      data-file-history
      aria-label={t('working.fileHistory.label', { path })}
    >
      <header className={styles.header}>
        <h2 className={styles.title}>{t('working.fileHistory.heading')}</h2>
        <IconButton
          icon={<CloseIcon />}
          aria-label={t('working.fileHistory.close', { path })}
          onClick={onClose}
        />
      </header>

      {data.status === 'ready' && (
        <div className={styles.fileSummary}>
          <strong className={styles.fileName}>{nameOf(path)}</strong>
          <span className={styles.filePath}>{path}</span>
          <dl className={styles.facts}>
            <div>
              <dt>{t('working.fileHistory.type')}</dt>
              <dd>{typeOf(selectedPath ?? path, activeChange, t)}</dd>
            </div>
            <div>
              <dt>{t('working.fileHistory.lastChange')}</dt>
              <dd>
                {latest
                  ? dateFormat.format(latest.commit.authoredAt)
                  : t('working.fileHistory.unknown')}
              </dd>
            </div>
            <div>
              <dt>{t('working.fileHistory.changes')}</dt>
              <dd>
                {activeChange
                  ? t('working.fileHistory.changeSummary', {
                      insertions: activeChange.insertions,
                      deletions: activeChange.deletions,
                    })
                  : t('working.fileHistory.unknown')}
              </dd>
            </div>
            <div>
              <dt>{t('working.fileHistory.versions')}</dt>
              <dd>{revisions.length}</dd>
            </div>
            {entries.length > 0 && (
              <div>
                <dt>{t('working.fileHistory.base')}</dt>
                <dd data-history-base-summary>
                  {!compared ? (
                    '—'
                  ) : base === undefined ? (
                    t('working.fileHistory.emptyTree')
                  ) : (
                    <code className={styles.sha} title={base}>
                      {shortSha(base)}
                    </code>
                  )}
                </dd>
              </div>
            )}
          </dl>
          {change.status === 'failed' && (
            <GitErrorPanel error={change.error} fixes={{ retry: change.reload }} />
          )}
        </div>
      )}

      <div className={styles.body} ref={bodyRef}>
        {data.status === 'loading' && (
          <div role="status" aria-label={t('working.fileHistory.loading', { path })}>
            {Array.from({ length: SKELETON_ROWS }, (_, index) => (
              <Skeleton key={index} variant="block" style={{ height: 'var(--row-height)' }} />
            ))}
          </div>
        )}

        {data.status === 'failed' && (
          <GitErrorPanel error={data.error} fixes={{ retry: data.reload }} />
        )}

        {data.status === 'ready' && entries.length === 0 && (
          <EmptyState
            size="sm"
            title={t('working.fileHistory.empty.title', { path })}
            description={t('working.fileHistory.empty.description')}
          />
        )}

        {entries.length > 0 && (
          <div style={{ minWidth: `calc(${String(graph.width)}px + 9rem)` }}>
            <VirtualList
              className={styles.list}
              items={entries}
              label={t('working.fileHistory.versions')}
              getKey={({ commit }) => commit.sha}
              isContextRow={(entry) => !isRevision(entry)}
              rowHeight={(entry) => graphForEntry(entry).metrics.rowHeight}
              scrollParent={bodyRef}
              handleRef={listRef}
              renderRow={(entry, { index }) => {
                const { commit } = entry;
                const { sha } = commit;
                const column = graphForEntry(entry);
                const current = sha === selectedSha;
                const isBase = sha === base;
                const marker = isBase ? 'base' : current ? 'current' : undefined;
                const drawing = (
                  <span className={styles.drawing} aria-hidden="true">
                    <CommitGraph column={column} row={index} author={commit.author.name} />
                    {marker && (
                      <span
                        className={styles.nodeMarker}
                        data-kind={marker}
                        style={{
                          left:
                            graphEdgePadding(column.metrics) +
                            laneCenter(layout.nodeAt(index).lane, column.metrics),
                          width:
                            Math.max(
                              column.metrics.nodeRadius * 2,
                              column.form === 'avatar' ? column.metrics.avatarSize : 0,
                            ) + 4,
                        }}
                      />
                    )}
                  </span>
                );

                if (entry.kind !== 'change') {
                  return (
                    <div
                      className={styles.context}
                      data-history-connector={entry.kind}
                      data-base={isBase ? '' : undefined}
                      data-current={current ? '' : undefined}
                    >
                      {drawing}
                      <span className={styles.contextText}>
                        <span className={styles.connector}>
                          {entry.kind === 'merge'
                            ? t('working.fileHistory.merge')
                            : t('working.fileHistory.fork')}
                        </span>
                        {isBase && (
                          <span className={hiddenStyles.hidden}>
                            {t('working.fileHistory.base')}
                          </span>
                        )}
                        {current && (
                          <span className={styles.current}>{t('working.fileHistory.current')}</span>
                        )}
                      </span>
                    </div>
                  );
                }

                const { mergedFrom } = entry;
                const sourceSha = mergedFrom ? shortSha(mergedFrom) : '';
                const [sourcePrefix, sourceSuffix] = mergedFrom
                  ? t('working.fileHistory.mergedFrom', { sha: sourceSha }).split(sourceSha)
                  : [];
                return (
                  <ContextMenu
                    items={menuFor(commit)}
                    label={t('working.menu.commit.label', { sha: shortSha(sha) })}
                    className={styles.row}
                  >
                    <button
                      type="button"
                      className={styles.open}
                      data-current={current ? '' : undefined}
                      data-base={isBase ? '' : undefined}
                      aria-current={current ? 'true' : undefined}
                      onClick={() => {
                        onOpenDiff(sha, entry.path);
                      }}
                    >
                      {drawing}
                      <span className={styles.rowText}>
                        <span className={styles.rowHeading}>
                          <span className={styles.summary}>{commit.summary}</span>
                          <code className={styles.sha}>{shortSha(sha)}</code>
                        </span>
                        <span className={styles.meta}>
                          {current && (
                            <span className={mergedFrom ? hiddenStyles.hidden : styles.current}>
                              {t('working.fileHistory.current')}
                            </span>
                          )}
                          {isBase && (
                            <span className={hiddenStyles.hidden}>
                              {t('working.fileHistory.base')}
                            </span>
                          )}
                          {mergedFrom ? (
                            <span
                              className={styles.mergedFrom}
                              title={t('working.fileHistory.mergedFrom', { sha: mergedFrom })}
                            >
                              <span>{sourcePrefix}</span>
                              <code className={styles.sha}>{sourceSha}</code>
                              <span>{sourceSuffix}</span>
                            </span>
                          ) : commit.parents.length > 1 ? (
                            <span>{t('working.fileHistory.merge')}</span>
                          ) : null}
                          <span className={styles.byline}>
                            {commit.author.name} · {dateFormat.format(commit.authoredAt)}
                          </span>
                        </span>
                      </span>
                    </button>
                  </ContextMenu>
                );
              }}
            />
          </div>
        )}
      </div>
    </section>
  );
}

function nameOf(path: string): string {
  return path.slice(path.lastIndexOf('/') + 1);
}

function typeOf(
  path: string,
  change: FileChange | null,
  t: ReturnType<typeof useI18n>['t'],
): string {
  if (change?.binary) return t('working.fileHistory.typeBinary');
  const extension = nameOf(path).includes('.') ? nameOf(path).split('.').pop() : undefined;
  return extension
    ? t('working.fileHistory.typeExtension', { extension: extension?.toUpperCase() ?? '' })
    : t('working.fileHistory.typeText');
}
