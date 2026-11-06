//! Port of cimb_translator/Interleave.h. Index math matches the C++ exactly.
//! Where C++ would divide by zero or read past the end (partitions that do not evenly
//! divide `size`), this panics instead.

/// Source index for each interleaved output slot.
pub fn interleave_indices(size: usize, num_chunks: usize, partitions: usize) -> Vec<usize> {
    if num_chunks == 0 {
        return (0..size).collect();
    }
    let part_size = size / partitions;
    assert!(part_size > 0, "interleave: size {size} too small for {partitions} partitions");
    let mut indices = Vec::with_capacity(size);
    for part in (0..size).step_by(part_size) {
        for chunk in 0..num_chunks {
            for i in (chunk..part_size).step_by(num_chunks) {
                indices.push(i + part);
            }
        }
    }
    indices
}

/// Inverse map: for each source index, the interleaved slot it lands in.
pub fn interleave_reverse(size: usize, num_chunks: usize, partitions: usize) -> Vec<usize> {
    let indices = interleave_indices(size, num_chunks, partitions);
    let mut inverted = vec![0; indices.len()];
    for (src, &dst) in indices.iter().enumerate() {
        inverted[dst] = src;
    }
    inverted
}

/// Reorders `positions` by `interleave_indices`.
pub fn interleave<T: Clone>(positions: &[T], num_chunks: usize, partitions: usize) -> Vec<T> {
    interleave_indices(positions.len(), num_chunks, partitions)
        .into_iter()
        .map(|i| positions[i].clone())
        .collect()
}
