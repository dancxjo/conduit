//! Four-track finite grid negotiation. Single-track contributions precede
//! two-track spans; each deficit is shared equally, remainder in track order.
//! No implicit placement or convergence solver. Span-connected block bands stay
//! together; an oversized band/cell explicitly refuses to the generic reader.
use super::fragment::BlockExtent;
use super::*;

pub(super) fn intrinsic(
    group: &Group<'_>,
    count: u8,
    demands: &[Demand; 32],
) -> Result<[Demand; 4], FaceSceneError> {
    let measure = |base, extent: fn(&Demand) -> u16| {
        size_tracks(
            base,
            group.gap,
            group.children.iter().map(|child| {
                let demand = &demands[usize::from(*child.node())];
                (
                    usize::from(*child.inline_track()),
                    usize::from(*child.inline_span()),
                    extent(demand),
                )
            }),
        )
    };
    let minimum = measure([0; 4], |d| d.minimum);
    let preferred = measure(minimum, |d| d.preferred);
    let mut tracks = [Demand::default(); 4];
    for track in 0..usize::from(count) {
        tracks[track].minimum =
            u16::try_from(minimum[track]).map_err(|_| FaceSceneError::InvalidExtent)?;
        tracks[track].preferred =
            u16::try_from(preferred[track]).map_err(|_| FaceSceneError::InvalidExtent)?;
    }
    for child in group.children {
        let grow = demands[usize::from(*child.node())].inline_grow;
        for track in &mut tracks[usize::from(*child.inline_track())
            ..usize::from(*child.inline_track() + *child.inline_span())]
        {
            track.inline_grow = track.inline_grow.max(grow);
        }
    }
    Ok(tracks)
}

// Different rows can constrain the same inline span, and vice versa.
// Coalesce before sharing deficits so child traversal cannot change geometry.
// At most four singles and three pairs, in physical track order on each axis.
fn size_tracks(
    mut tracks: [u32; 4],
    gap: u16,
    cells: impl Iterator<Item = (usize, usize, u16)>,
) -> [u32; 4] {
    let mut pairs = [0u16; 3];
    for (start, span, extent) in cells {
        if span == 1 {
            tracks[start] = tracks[start].max(u32::from(extent));
        } else {
            debug_assert_eq!(span, 2);
            pairs[start] = pairs[start].max(extent);
        }
    }
    for (start, required) in pairs.into_iter().enumerate() {
        let current = tracks[start] + tracks[start + 1] + u32::from(gap);
        let deficit = u32::from(required).saturating_sub(current);
        tracks[start] += deficit.div_ceil(2);
        tracks[start + 1] += deficit / 2;
    }
    tracks
}

struct Cell {
    start: usize,
    span: usize,
    x: u16,
    fragment: Fragment,
}

pub(super) fn arrange(
    context: &Context<'_>,
    candidate: &ComponentLayoutCandidate,
    group: &Group<'_>,
    counts: (u8, u8),
    width: u16,
    height: u16,
    demands: &[Demand; 32],
) -> Result<Vec<Fragment>, FaceSceneError> {
    let (inline_count, block_count) = (usize::from(counts.0), usize::from(counts.1));
    let tracks = intrinsic(group, counts.0, demands)?;
    let widths = structure::allocate(&tracks[..inline_count], width, group.gap)?;
    let used = widths[..inline_count]
        .iter()
        .map(|value| u32::from(*value))
        .sum::<u32>()
        + u32::from(group.gap) * (inline_count - 1) as u32;
    let mut origins = [0u16; 4];
    origins[0] = offset(group.inline, width, used as u16);
    for track in 1..inline_count {
        origins[track] = add(origins[track - 1], add(widths[track - 1], group.gap)?)?;
    }
    let mut cells = Vec::new();
    let mut boundary = [true; 5];
    for child in group.children {
        let start = usize::from(*child.inline_track());
        let span = usize::from(*child.inline_span());
        let available = widths[start..start + span]
            .iter()
            .try_fold(0u16, |sum, width| add(sum, *width))?;
        let available = add(available, group.gap * (span - 1) as u16)?;
        let demand = demands[usize::from(*child.node())];
        let child_width = if matches!(group.inline, Alignment::Stretch) {
            available
        } else {
            available.min(demand.preferred)
        };
        let mut fragments = super::compose::arrange(
            context,
            candidate,
            usize::from(*child.node()),
            child_width,
            height,
            demands,
        )?;
        if fragments.len() > 1 {
            return Err(FaceSceneError::UnsupportedStructure);
        }
        let start = usize::from(*child.block_track());
        let span = usize::from(*child.block_span());
        if span == 2 {
            boundary[start + 1] = false;
        }
        if let Some(fragment) = fragments.pop() {
            cells.push(Cell {
                start,
                span,
                x: add(
                    origins[usize::from(*child.inline_track())],
                    offset(group.inline, available, child_width),
                )?,
                fragment,
            });
        }
    }
    let block_tracks = size_tracks(
        [0; 4],
        group.gap,
        cells
            .iter()
            .map(|cell| (cell.start, cell.span, cell.fragment.height)),
    );
    let mut pages = Vec::new();
    let mut current = Fragment::empty();
    let mut start = 0;
    let mut page_origin = 0u32;
    let mut last_marker = 0;
    while start < block_count {
        let end = (start + 1..=block_count)
            .find(|index| boundary[*index])
            .unwrap_or(block_count);
        let selected: Vec<_> = cells
            .iter()
            .enumerate()
            .filter(|(_, cell)| cell.start >= start && cell.start < end)
            .map(|(index, _)| index)
            .collect();
        if !selected.is_empty() {
            let band_height = block_tracks[start..end].iter().sum::<u32>()
                + u32::from(group.gap) * (end - start - 1) as u32;
            if band_height > u32::from(height) {
                return Err(FaceSceneError::UnsupportedStructure);
            }
            let mut band = Fragment::empty();
            band.height = band_height as u16;
            for index in selected {
                let cell = &mut cells[index];
                let y = block_tracks[start..cell.start].iter().sum::<u32>()
                    + u32::from(group.gap) * (cell.start - start) as u32;
                let available = block_tracks[cell.start..cell.start + cell.span]
                    .iter()
                    .sum::<u32>()
                    + u32::from(group.gap) * (cell.span - 1) as u32;
                let y = add(
                    y as u16,
                    offset(group.block, available as u16, cell.fragment.height),
                )?;
                cell.fragment.translate(cell.x, y);
                band.cost += cell.fragment.cost;
                band.entries.append(&mut cell.fragment.entries);
            }
            if !band.fits(band.height, 0, 0, height) {
                return Err(FaceSceneError::SceneBound);
            }
            for (index, entry) in band.entries.iter_mut().enumerate() {
                entry.break_before = index == 0;
            }
            band.entries[0].extent = Some(BlockExtent {
                origin: 0,
                end: band.height,
                inset: 0,
            });
            let origin =
                block_tracks[..start].iter().sum::<u32>() + u32::from(group.gap) * start as u32;
            let mut y = origin.saturating_sub(page_origin);
            let target = y + band_height;
            if target > u32::from(height)
                || !current.fits(target as u16, band.entries.len(), band.cost, height)
            {
                if current.entries.is_empty() {
                    return Err(FaceSceneError::UnsupportedStructure);
                }
                let cause = LayoutContinuation::pressure(
                    target > u32::from(height),
                    current.entries.len() + band.entries.len() > MAX_PAGE_ROWS,
                    current.cost + band.cost + chrome::COMMANDS
                        >= conduit_face::MAX_GRAPHICS_COMMANDS,
                )
                .map(LayoutContinuation::keeping_group);
                pages.push(current);
                current = Fragment::empty();
                current.continuation = cause;
                page_origin = origin;
                y = 0;
            }
            band.translate(0, y as u16);
            current.height = add(y as u16, band.height)?;
            current.cost += band.cost;
            last_marker = current.entries.len();
            current.entries.extend(band.entries);
        }
        start = end;
    }
    if !current.entries.is_empty() {
        let total = block_tracks[..block_count].iter().sum::<u32>()
            + u32::from(group.gap) * (block_count - 1) as u32;
        let end = total - page_origin;
        if end > u32::from(height) {
            return Err(FaceSceneError::UnsupportedStructure);
        }
        current.height = end as u16;
        current
            .entries
            .get_mut(last_marker)
            .and_then(|entry| entry.extent.as_mut())
            .ok_or(FaceSceneError::InvalidExtent)?
            .end = end as u16;
        pages.push(current);
    }
    Ok(pages)
}

#[cfg(test)]
mod span_tests {
    use super::size_tracks;

    #[test]
    fn overlapping_tracks_ignore_cell_order_and_keep_odd_remainders() {
        let mut cells = [(1, 2, 74), (0, 2, 42), (0, 2, 83), (0, 1, 11)];
        // With a three-unit gap the first pair needs another 69 units,
        // then the second needs 37. A weaker duplicate cannot affect rounding.
        let expected = [46, 53, 18, 0];
        for _ in 0..cells.len() {
            assert_eq!(size_tracks([0; 4], 3, cells.into_iter()), expected);
            assert_eq!(size_tracks([0; 4], 3, cells.into_iter().rev()), expected);
            cells.rotate_left(1);
        }
        assert_eq!(
            size_tracks(expected, 3, [(1, 2, 75)].into_iter()),
            [46, 54, 18, 0]
        );
    }
}
