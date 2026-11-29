//! AVL tree
use alloc::boxed::Box;
use core::error::Error;
use core::fmt;
use core::ptr::NonNull;

type NodeRef<T> = NonNull<Node<T>>;

unsafe impl<T: AvlNode + Send> Send for Avl<T> {}

struct Node<T: AvlNode> {
    value: T,
    left: Option<NodeRef<T>>,
    right: Option<NodeRef<T>>,
    parent: Option<NodeRef<T>>,
    heigth: usize,
}

impl<T: AvlNode> Node<T> {
    fn new(value: T) -> Result<NodeRef<T>, AvlError> {
        Box::try_new(Self {
            value,
            left: None,
            right: None,
            parent: None,
            heigth: 1,
        })
        .map_err(|_| AvlError::NoMemory)
        .map(|x| unsafe { NonNull::new_unchecked(Box::leak(x)) })
    }

    fn drop(node: Option<NodeRef<T>>) {
        if let Some(mut node) = node {
            unsafe {
                let left = node.as_ref().left;
                let right = node.as_ref().right;

                _ = Box::from_raw(node.as_mut());
                Self::drop(left);
                Self::drop(right);
            }
        }
    }

    fn drop_no_children(node: NodeRef<T>) {
        unsafe {
            assert!(node.as_ref().left.is_none());
            assert!(node.as_ref().right.is_none());

            Self::drop(Some(node));
        }
    }

    fn num_children(node: NodeRef<T>) -> usize {
        unsafe { node.as_ref().left.is_some() as usize + node.as_ref().right.is_some() as usize }
    }

    fn update_stat(&mut self) {
        unsafe {
            let right = self.right.map(|x| x.as_ref().heigth).unwrap_or(0);
            let left = self.left.map(|x| x.as_ref().heigth).unwrap_or(0);

            self.value.update_node(
                self.left.map(|x| &x.as_ref().value),
                self.right.map(|x| &x.as_ref().value),
            );
            self.heigth = 1 + right.max(left);
        }
    }

    fn balance(&self) -> isize {
        unsafe {
            let left = self.left.map(|x| x.as_ref().heigth).unwrap_or(0);
            let right = self.right.map(|x| x.as_ref().heigth).unwrap_or(0);

            left as isize - right as isize
        }
    }

    fn rotate(mut node: NodeRef<T>) -> NodeRef<T> {
        unsafe {
            node.as_mut().update_stat();

            let balance = node.as_ref().balance();

            assert!(balance <= 2 && balance >= -2);

            if balance == 2 {
                let left = node.as_ref().left.unwrap();
                let balance = left.as_ref().balance();

                if balance >= 0 {
                    Self::rotate_right(left)
                } else {
                    let middle = left.as_ref().right.unwrap();

                    let new_left = Self::rotate_left(middle);
                    Self::rotate_right(new_left)
                }
            } else if balance == -2 {
                let right = node.as_ref().right.unwrap();
                let balance = right.as_ref().balance();

                if balance <= 0 {
                    Self::rotate_left(right)
                } else {
                    let middle = right.as_ref().left.unwrap();

                    let new_right = Self::rotate_right(middle);
                    Self::rotate_left(new_right)
                }
            } else {
                node
            }
        }
    }

    //
    // A
    //  \
    //   B <--- rotate here
    //  /  \
    // D    C
    //
    //    B
    //   / \
    //  A   C
    //   \
    //    D
    fn rotate_left(node: NodeRef<T>) -> NodeRef<T> {
        unsafe {
            let mut a = node.as_ref().parent.unwrap();
            let d = node.as_ref().left;
            let mut b = node;

            b.as_mut().left = Some(a);
            a.as_mut().right = d;

            b.as_mut().parent = a.as_ref().parent;
            a.as_mut().parent = Some(b);

            a.as_mut().update_stat();
            b.as_mut().update_stat();

            if let Some(mut d) = d {
                d.as_mut().parent = Some(a);
            }

            b
        }
    }

    //
    //     A
    //    /
    //   B <--- rotate here
    //  /  \
    // C    D
    //
    //     B
    //    / \
    //   C   A
    //      /
    //     D
    fn rotate_right(node: NodeRef<T>) -> NodeRef<T> {
        unsafe {
            let mut a = node.as_ref().parent.unwrap();
            let d = node.as_ref().right;
            let mut b = node;

            b.as_mut().right = Some(a);
            a.as_mut().left = d;

            b.as_mut().parent = a.as_ref().parent;
            a.as_mut().parent = Some(b);

            a.as_mut().update_stat();
            b.as_mut().update_stat();

            if let Some(mut d) = d {
                d.as_mut().parent = Some(a);
            }

            b
        }
    }

    fn next_inorder(node: NodeRef<T>) -> Option<NodeRef<T>> {
        unsafe {
            if let Some(right) = node.as_ref().right {
                // If right sub-tree exists, then it's the left most value in that subtree
                let mut iter = right;

                while let Some(left) = iter.as_ref().left {
                    iter = left;
                }

                Some(iter)
            } else {
                // Otherwise it's the first ancestor that contains current node in left
                // sub-tree
                let mut iter = node;

                while let Some(parent) = iter.as_ref().parent {
                    if parent.as_ref().left == Some(iter) {
                        return Some(parent);
                    } else {
                        iter = parent;
                    }
                }

                None
            }
        }
    }

    fn prev_inorder(node: NodeRef<T>) -> Option<NodeRef<T>> {
        unsafe {
            if let Some(left) = node.as_ref().left {
                // If left sub-tree exists, then it's the right most value in that subtree
                let mut iter = left;

                while let Some(right) = iter.as_ref().right {
                    iter = right;
                }

                Some(iter)
            } else {
                // Otherwise it's the first ancestor that contains current node in right
                // sub-tree
                let mut iter = node;

                while let Some(parent) = iter.as_ref().parent {
                    if parent.as_ref().right == Some(iter) {
                        return Some(parent);
                    } else {
                        iter = parent;
                    }
                }

                None
            }
        }
    }
}

pub struct Avl<T: AvlNode> {
    root: Option<NodeRef<T>>,
    size: usize,
}

impl<T: AvlNode> Avl<T> {
    pub fn new() -> Self {
        Self {
            root: None,
            size: 0,
        }
    }

    fn relink_parent(
        &mut self,
        parent: Option<NodeRef<T>>,
        node: NodeRef<T>,
        new: Option<NodeRef<T>>,
    ) {
        unsafe {
            if let Some(mut parent) = parent {
                if parent.as_ref().left == Some(node) {
                    parent.as_mut().left = new;
                } else {
                    debug_assert_eq!(parent.as_ref().right, Some(node));
                    parent.as_mut().right = new;
                }
            } else {
                debug_assert_eq!(self.root, Some(node));
                self.root = new;
            }

            if let Some(mut new) = new {
                new.as_mut().parent = parent;
            }
        }
    }

    fn rebalance_upwards(&mut self, mut node: Option<NodeRef<T>>) {
        while let Some(current) = node {
            unsafe {
                // Rotating current changes its parent, so save the old parent first.
                let parent = current.as_ref().parent;
                let root = Node::rotate(current);

                self.relink_parent(parent, current, Some(root));
                node = parent;
            }
        }
    }

    fn insert_internal(node: Option<NodeRef<T>>, new: NodeRef<T>, found: &mut bool) -> NodeRef<T> {
        unsafe {
            if let Some(mut node) = node {
                match new.as_ref().value.cmp(&node.as_ref().value) {
                    core::cmp::Ordering::Less => {
                        let nd = node.as_mut();

                        nd.left = Some(Self::insert_internal(nd.left, new, found));
                        nd.left.unwrap().as_mut().parent = Some(node);
                        Node::rotate(node)
                    }
                    core::cmp::Ordering::Greater => {
                        let nd = node.as_mut();

                        nd.right = Some(Self::insert_internal(nd.right, new, found));
                        nd.right.unwrap().as_mut().parent = Some(node);
                        Node::rotate(node)
                    }
                    core::cmp::Ordering::Equal => {
                        *found = true;
                        node
                    }
                }
            } else {
                new
            }
        }
    }

    fn contains_internal(node: Option<NodeRef<T>>, val: &T) -> bool {
        if let Some(node) = node {
            unsafe {
                match val.cmp(&node.as_ref().value) {
                    core::cmp::Ordering::Less => Self::contains_internal(node.as_ref().left, val),
                    core::cmp::Ordering::Greater => {
                        Self::contains_internal(node.as_ref().right, val)
                    }
                    core::cmp::Ordering::Equal => true,
                }
            }
        } else {
            false
        }
    }

    fn detach_min(mut node: NodeRef<T>) -> (Option<NodeRef<T>>, NodeRef<T>) {
        unsafe {
            if let Some(left) = node.as_ref().left {
                let (root, successor) = Self::detach_min(left);

                node.as_mut().left = root;

                if let Some(mut root) = root {
                    root.as_mut().parent = Some(node);
                }

                (Some(Node::rotate(node)), successor)
            } else {
                let parent = node.as_ref().parent;
                let right = node.as_mut().right.take();

                if let Some(mut right) = right {
                    right.as_mut().parent = parent;
                }

                node.as_mut().parent = None;
                (right, node)
            }
        }
    }

    fn remove_node(&mut self, mut node: NodeRef<T>) {
        unsafe {
            let parent = node.as_ref().parent;
            let rebalance = match Node::num_children(node) {
                0 | 1 => {
                    let child = node.as_mut().left.take().or(node.as_mut().right.take());

                    self.relink_parent(parent, node, child);
                    parent
                }
                2 => {
                    let right = node.as_mut().right.take().unwrap();
                    let (root, mut successor) = Self::detach_min(right);

                    successor.as_mut().left = node.as_mut().left.take();
                    successor.as_mut().right = root;

                    if let Some(mut left) = successor.as_ref().left {
                        left.as_mut().parent = Some(successor);
                    }

                    if let Some(mut right) = root {
                        right.as_mut().parent = Some(successor);
                    }

                    self.relink_parent(parent, node, Some(successor));
                    Some(successor)
                }
                _ => unreachable!(),
            };

            node.as_mut().parent = None;
            self.size -= 1;

            self.rebalance_upwards(rebalance);
            Node::drop_no_children(node);
        }
    }

    fn lower_bound_internal<Q>(&self, val: &Q) -> Option<NodeRef<T>>
    where
        T: PartialOrd<Q>,
    {
        let mut iter = self.root;
        let mut candidate = None;

        while let Some(i) = iter {
            unsafe {
                match i.as_ref().value.partial_cmp(val) {
                    Some(core::cmp::Ordering::Less) => {
                        // Node that we are looking for is on the right. Current one cannot be
                        // the answer, since it's less than target
                        iter = i.as_ref().right;
                    }
                    Some(core::cmp::Ordering::Greater) => {
                        // This might be the answer, so save it for future and look for smaller
                        // ones
                        candidate = iter;
                        iter = i.as_ref().left;
                    }
                    Some(core::cmp::Ordering::Equal) => {
                        candidate = iter;
                        break;
                    },
                    _ => panic!("wtf"),
                }
            }
        }

        candidate
    }

    /// Number of inserted elements
    pub fn size(&self) -> usize {
        self.size
    }

    /// Checks if tree is empty
    pub fn is_empty(&self) -> bool {
        self.size() == 0
    }

    /// Cursor pointing to the root node, or no element if the tree is empty.
    pub fn root(&self) -> Cursor<'_, T> {
        Cursor {
            current: self.root,
            _pd: core::marker::PhantomData,
        }
    }

    /// Find first value that is equal or greater to passed one
    pub fn lower_bound<'a, Q>(&'a self, val: &Q) -> Cursor<'a, T>
    where
        T: PartialOrd<Q>,
    {
        Cursor {
            current: self.lower_bound_internal(val),
            _pd: core::marker::PhantomData,
        }
    }

    /// Find first value that is equal or greater to passed one
    pub fn lower_bound_mut<'a, Q>(&'a mut self, val: &Q) -> CursorMut<'a, T>
    where
        T: PartialOrd<Q>,
    {
        CursorMut {
            current: self.lower_bound_internal(val),
            tree: self,
        }
    }

    /// Removes a node and returns if it was inserted previously
    pub fn remove(&mut self, val: &T) -> bool {
        let Some(node) = self.lower_bound_internal(val) else {
            return false;
        };

        if unsafe { &node.as_ref().value } != val {
            return false;
        }

        self.remove_node(node);
        true
    }

    /// Checks if value is present in the tree
    pub fn contains(&self, val: &T) -> bool {
        Self::contains_internal(self.root, val)
    }

    /// Inserts new value into the tree
    pub fn insert(&mut self, val: T) -> Result<bool, AvlError> {
        let mut found = false;
        let new = Node::new(val)?;

        self.root = Some(Self::insert_internal(self.root, new, &mut found));

        if found {
            Node::drop(Some(new));
        } else {
            self.size += 1;
        }

        Ok(!found)
    }
}

impl<T: AvlNode> Drop for Avl<T> {
    fn drop(&mut self) {
        Node::drop(self.root)
    }
}

/// In-order iterator over the tree
pub struct Cursor<'a, T: AvlNode> {
    current: Option<NodeRef<T>>,
    _pd: core::marker::PhantomData<&'a Avl<T>>,
}

impl<T: AvlNode> Cursor<'_, T> {
    /// Element that cursor points to
    pub fn current(&self) -> Option<&T> {
        self.current.map(|x| unsafe { &x.as_ref().value })
    }

    /// Move the cursor to the next in-order element
    pub fn move_next(&mut self) {
        if let Some(current) = self.current {
            self.current = Node::next_inorder(current);
        }
    }

    /// Move the cursor to the next in-order element
    pub fn move_prev(&mut self) {
        if let Some(current) = self.current {
            self.current = Node::prev_inorder(current);
        }
    }

    /// Move the cursor to the left child of the current node.
    pub fn move_left(&mut self) {
        self.current = self.current.and_then(|x| unsafe { x.as_ref().left });
    }

    /// Move the cursor to the right child of the current node.
    pub fn move_right(&mut self) {
        self.current = self.current.and_then(|x| unsafe { x.as_ref().right });
    }

    /// Get the left value of the current node
    pub fn left(&self) -> Option<&T> {
        self.current
            .and_then(|x| unsafe { x.as_ref().left })
            .map(|x| unsafe { &x.as_ref().value })
    }

    /// Get the right value of the current node
    pub fn right(&self) -> Option<&T> {
        self.current
            .and_then(|x| unsafe { x.as_ref().right })
            .map(|x| unsafe { &x.as_ref().value })
    }
}

/// Mutable in-order iterator over the tree
pub struct CursorMut<'a, T: AvlNode> {
    tree: &'a mut Avl<T>,
    current: Option<NodeRef<T>>,
}

impl<T: AvlNode> CursorMut<'_, T> {
    /// Element that cursor points to
    pub fn current(&mut self) -> Option<&mut T> {
        self.current.map(|mut x| unsafe { &mut x.as_mut().value })
    }

    /// Move the cursor to the next in-order element
    pub fn move_next(&mut self) {
        if let Some(current) = self.current {
            self.current = Node::next_inorder(current);
        }
    }

    /// Move the cursor to the next in-order element
    pub fn move_prev(&mut self) {
        if let Some(current) = self.current {
            self.current = Node::prev_inorder(current);
        }
    }

    /// Remove current element and move cursor to the next
    pub fn remove_current(&mut self) {
        if let Some(current) = self.current {
            self.current = Node::next_inorder(current);
            self.tree.remove_node(current);
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum AvlError {
    NoMemory,
}

impl Error for AvlError {}

impl fmt::Display for AvlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

pub trait AvlNode: Ord {
    unsafe fn update_node(&mut self, _left: Option<&Self>, _right: Option<&Self>) {}
}

#[cfg(test)]
mod test {
    use super::*;

    impl AvlNode for i32 {}
    impl AvlNode for &i32 {}

    fn tree_check<T: AvlNode>(tree: &Avl<T>) {
        fn node_check<T: AvlNode>(
            node: Option<NodeRef<T>>,
            parent: Option<NodeRef<T>>,
            min: Option<&T>,
            max: Option<&T>,
        ) -> (usize, usize) {
            let Some(current) = node else {
                return (0, 0);
            };

            unsafe {
                let node = current.as_ref();

                assert_eq!(node.parent, parent);

                if let Some(min) = min {
                    assert!(&node.value > min);
                }

                if let Some(max) = max {
                    assert!(&node.value < max);
                }

                let (left_height, left_size) =
                    node_check(node.left, Some(current), min, Some(&node.value));
                let (right_height, right_size) =
                    node_check(node.right, Some(current), Some(&node.value), max);
                let height = 1 + left_height.max(right_height);

                assert_eq!(node.heigth, height);
                assert!(left_height.abs_diff(right_height) <= 1);

                (height, 1 + left_size + right_size)
            }
        }

        let (_, size) = node_check(tree.root, None, None, None);

        assert_eq!(tree.size, size);
    }

    fn insert_check_root(values: &[i32], root: i32) {
        let mut tree = Avl::new();

        for i in values {
            assert_eq!(tree.insert(i), Ok(true));
        }

        unsafe { assert_eq!(tree.root.unwrap().as_mut().value, &root) }

        for i in values {
            assert_eq!(tree.contains(&i), true);
        }
    }

    fn insert_remove_check_root(insert: &[i32], remove: &[i32], root: Option<i32>) {
        let mut tree = Avl::new();

        for i in insert {
            assert_eq!(tree.insert(i), Ok(true));
            tree_check(&tree);
        }

        for i in remove {
            assert_eq!(tree.remove(&i), true);
            assert_eq!(tree.contains(&i), false);
            tree_check(&tree);
        }

        unsafe { assert_eq!(tree.root.map(|x| x.as_ref().value), root.as_ref()) }

        for i in insert {
            assert_eq!(tree.contains(&i), !remove.contains(i));
        }

        assert_eq!(tree.size, insert.len() - remove.len());
    }

    fn lower_bound_test(insert: &[i32], lb: &[(i32, Option<i32>)]) {
        let mut tree = Avl::new();

        for i in insert {
            assert_eq!(tree.insert(*i), Ok(true));
        }

        for (val, res) in lb {
            assert_eq!(tree.lower_bound(val).current(), res.as_ref());
        }
    }

    fn lower_bound_test_cursor(insert: &[i32], lb: &[(i32, &[i32])]) {
        let mut tree = Avl::new();

        for i in insert {
            assert_eq!(tree.insert(*i), Ok(true));
        }

        for (val, res) in lb {
            let mut cursor = tree.lower_bound(val);

            for i in *res {
                assert_eq!(cursor.current(), Some(i));
                cursor.move_next();
            }

            assert_eq!(cursor.current(), None);
            cursor.move_next();
            assert_eq!(cursor.current(), None);
        }
    }

    fn lower_bound_test_cursor_prev(insert: &[i32], lb: &[(i32, &[i32])]) {
        let mut tree = Avl::new();

        for i in insert {
            assert_eq!(tree.insert(*i), Ok(true));
        }

        for (val, res) in lb {
            let mut cursor = tree.lower_bound(val);

            for i in *res {
                assert_eq!(cursor.current(), Some(i));
                cursor.move_prev();
            }

            assert_eq!(cursor.current(), None);
            cursor.move_prev();
            assert_eq!(cursor.current(), None);
        }
    }

    fn lower_bound_test_cursor_remove(insert: &[i32], val: i32, remove: &[(i32, Option<i32>)]) {
        let mut tree = Avl::new();

        for i in insert {
            assert_eq!(tree.insert(*i), Ok(true));
        }

        let mut cursor = tree.lower_bound_mut(&val);

        for (step, (val, next)) in remove.iter().enumerate() {
            assert_eq!(cursor.current(), Some(val));
            cursor.remove_current();

            let expected = next.and_then(|x| cursor.tree.lower_bound_internal(&x));

            // Check the pointer before reading a potentially freed successor.
            assert_eq!(
                cursor.current, expected,
                "cursor should point to {:?} after removing {}",
                next, val,
            );
            assert_eq!(cursor.current(), next.as_ref());
            assert_eq!(cursor.tree.size, insert.len() - step - 1);
            tree_check(cursor.tree);

            for i in insert {
                let removed = remove[..=step].iter().any(|(val, _)| val == i);

                assert_eq!(cursor.tree.contains(i), !removed);
            }
        }

        if remove.is_empty() {
            assert_eq!(cursor.current(), None);
        }

        if cursor.current().is_none() {
            let size = cursor.tree.size;

            cursor.remove_current();
            assert_eq!(cursor.current(), None);
            assert_eq!(cursor.tree.size, size);
        }
    }

    #[test]
    fn insert_rotation() {
        insert_check_root(&[30, 20, 10], 20);
        insert_check_root(&[10, 20, 30], 20);
        insert_check_root(&[30, 10, 20], 20);
        insert_check_root(&[10, 30, 20], 20);
        insert_check_root(&[10, 30, 20], 20);
        insert_check_root(&[10, 20, 30, 40, 50], 20);
    }

    #[test]
    fn remove_rotataion() {
        insert_remove_check_root(&[30, 20, 10], &[10], Some(20));
        insert_remove_check_root(&[30, 20, 10], &[10, 20], Some(30));
        insert_remove_check_root(&[30, 20, 10], &[10, 20, 30], None);

        insert_remove_check_root(&[10, 20, 30, 40, 50], &[20], Some(30));
        insert_remove_check_root(&[10, 20, 30, 40, 50], &[30], Some(20));
    }

    #[test]
    fn remove_leaf() {
        insert_remove_check_root(&[], &[], None);
        insert_remove_check_root(&[20], &[20], None);
        insert_remove_check_root(&[20, 10, 30], &[10], Some(20));
        insert_remove_check_root(&[20, 10, 30], &[30], Some(20));
    }

    #[test]
    fn remove_one_child() {
        insert_remove_check_root(&[20, 10], &[20], Some(10));
        insert_remove_check_root(&[20, 30], &[20], Some(30));

        insert_remove_check_root(&[40, 20, 60, 10], &[20], Some(40));
        insert_remove_check_root(&[40, 20, 60, 30], &[20], Some(40));
        insert_remove_check_root(&[40, 20, 60, 50], &[60], Some(40));
        insert_remove_check_root(&[40, 20, 60, 70], &[60], Some(40));
    }

    #[test]
    fn remove_two_children() {
        insert_remove_check_root(&[20, 10, 30], &[20], Some(30));
        insert_remove_check_root(&[20, 10, 30, 40], &[20], Some(30));

        insert_remove_check_root(&[40, 20, 70, 10, 30, 50, 80], &[40], Some(50));
        insert_remove_check_root(&[40, 20, 70, 10, 30, 50, 80, 60], &[40], Some(50));

        insert_remove_check_root(&[40, 20, 60, 10, 30, 50, 70], &[20], Some(40));
        insert_remove_check_root(&[40, 20, 60, 10, 30, 50, 70], &[60], Some(40));
    }

    #[test]
    fn remove_single_rotation() {
        insert_remove_check_root(&[4, 2, 6, 1], &[6], Some(2));
        insert_remove_check_root(&[4, 2, 6, 7], &[2], Some(6));

        insert_remove_check_root(&[4, 2, 6, 1, 3], &[6], Some(2));
        insert_remove_check_root(&[4, 2, 6, 5, 7], &[2], Some(6));
    }

    #[test]
    fn remove_double_rotation() {
        insert_remove_check_root(&[5, 2, 7, 3], &[7], Some(3));
        insert_remove_check_root(&[3, 1, 6, 5], &[1], Some(5));

        insert_remove_check_root(&[8, 4, 10, 2, 6, 11, 7], &[11], Some(6));
        insert_remove_check_root(&[8, 6, 12, 5, 10, 14, 9], &[5], Some(10));
    }

    #[test]
    fn remove_subtree_rotation() {
        insert_remove_check_root(&[8, 4, 12, 2, 6, 10, 14, 1, 3], &[6], Some(8));
        insert_remove_check_root(&[8, 4, 12, 2, 6, 10, 14, 13, 15], &[10], Some(8));
    }

    #[test]
    fn remove_all() {
        insert_remove_check_root(&[4, 2, 6, 1, 3, 5, 7], &[1, 2, 3], Some(6));
        insert_remove_check_root(&[4, 2, 6, 1, 3, 5, 7], &[1, 2, 3, 4, 5, 6, 7], None);

        insert_remove_check_root(&[4, 2, 6, 1, 3, 5, 7], &[7, 6, 5], Some(2));
        insert_remove_check_root(&[4, 2, 6, 1, 3, 5, 7], &[7, 6, 5, 4, 3, 2, 1], None);
    }

    #[test]
    fn remove_missing() {
        let mut tree = Avl::new();

        assert_eq!(tree.remove(&20), false);

        for i in [20, 10, 30] {
            assert_eq!(tree.insert(i), Ok(true));
        }

        for i in [5, 15, 25, 35] {
            assert_eq!(tree.remove(&i), false);
        }

        unsafe { assert_eq!(tree.root.unwrap().as_ref().value, 20) }
        assert_eq!(tree.size, 3);

        assert_eq!(tree.remove(&10), true);
        assert_eq!(tree.remove(&10), false);
        assert_eq!(tree.size, 2);
        assert_eq!(tree.contains(&10), false);
        assert_eq!(tree.contains(&20), true);
        assert_eq!(tree.contains(&30), true);
    }

    #[test]
    fn lower_bound() {
        lower_bound_test(
            &[10, 20, 30],
            &[(10, Some(10)), (20, Some(20)), (30, Some(30))],
        );
        lower_bound_test(
            &[10, 20, 30],
            &[(5, Some(10)), (15, Some(20)), (25, Some(30))],
        );
        lower_bound_test(&[10, 20, 30], &[(35, None), (31, None), (0, Some(10))]);
        lower_bound_test(&[], &[(10, None), (20, None), (0, None)]);
    }

    #[test]
    fn lower_bound_key() {
        #[derive(Eq, PartialEq, Ord, PartialOrd)]
        struct Value(i32);

        impl AvlNode for Value {}

        impl PartialEq<i32> for Value {
            fn eq(&self, other: &i32) -> bool {
                self.0 == *other
            }
        }

        impl PartialOrd<i32> for Value {
            fn partial_cmp(&self, other: &i32) -> Option<core::cmp::Ordering> {
                Some(self.0.cmp(other))
            }
        }

        let mut tree = Avl::new();

        for val in [10, 20, 30] {
            assert_eq!(tree.insert(Value(val)), Ok(true));
        }

        for (val, expected) in [(0, Some(10)), (20, Some(20)), (25, Some(30)), (40, None)] {
            assert_eq!(tree.lower_bound(&val).current().map(|x| x.0), expected);
            assert_eq!(tree.lower_bound_mut(&val).current().map(|x| x.0), expected);
        }
    }

    #[test]
    fn cursor_next() {
        lower_bound_test_cursor(
            &[10, 20, 30],
            &[(10, &[10, 20, 30]), (20, &[20, 30]), (30, &[30])],
        );
        lower_bound_test_cursor(
            &[10, 20, 30],
            &[(5, &[10, 20, 30]), (15, &[20, 30]), (25, &[30])],
        );
        lower_bound_test_cursor(&[10, 20, 30], &[(35, &[]), (31, &[]), (0, &[10, 20, 30])]);
    }

    #[test]
    fn cursor_empty() {
        lower_bound_test_cursor(&[], &[(10, &[]), (20, &[]), (0, &[])]);
    }

    #[test]
    fn cursor_single_node() {
        lower_bound_test_cursor(&[20], &[(10, &[20]), (20, &[20]), (30, &[])]);
    }

    #[test]
    fn cursor_next_subtree() {
        lower_bound_test_cursor(
            &[40, 20, 60, 10, 30, 50, 70, 45],
            &[
                (10, &[10, 20, 30, 40, 45, 50, 60, 70]),
                (30, &[30, 40, 45, 50, 60, 70]),
                (40, &[40, 45, 50, 60, 70]),
                (41, &[45, 50, 60, 70]),
                (50, &[50, 60, 70]),
                (70, &[70]),
            ],
        );
    }

    #[test]
    fn cursor_after_rotation() {
        for insert in [[30, 20, 10], [10, 20, 30], [30, 10, 20], [10, 30, 20]] {
            lower_bound_test_cursor(
                &insert,
                &[(5, &[10, 20, 30]), (15, &[20, 30]), (25, &[30]), (35, &[])],
            );
        }
    }

    #[test]
    fn cursor_integer_bounds() {
        lower_bound_test_cursor(
            &[i32::MIN, 0, i32::MAX],
            &[
                (i32::MIN, &[i32::MIN, 0, i32::MAX]),
                (-1, &[0, i32::MAX]),
                (0, &[0, i32::MAX]),
                (1, &[i32::MAX]),
                (i32::MAX, &[i32::MAX]),
            ],
        );
    }

    #[test]
    fn cursor_prev() {
        lower_bound_test_cursor_prev(
            &[10, 20, 30],
            &[(10, &[10]), (20, &[20, 10]), (30, &[30, 20, 10])],
        );
        lower_bound_test_cursor_prev(
            &[10, 20, 30],
            &[(5, &[10]), (15, &[20, 10]), (25, &[30, 20, 10])],
        );
        lower_bound_test_cursor_prev(&[10, 20, 30], &[(35, &[]), (31, &[]), (0, &[10])]);
    }

    #[test]
    fn cursor_prev_empty() {
        lower_bound_test_cursor_prev(&[], &[(10, &[]), (20, &[]), (0, &[])]);
    }

    #[test]
    fn cursor_prev_single_node() {
        lower_bound_test_cursor_prev(&[20], &[(10, &[20]), (20, &[20]), (30, &[])]);
    }

    #[test]
    fn cursor_prev_subtree() {
        lower_bound_test_cursor_prev(
            &[40, 20, 60, 10, 30, 50, 70, 35],
            &[
                (70, &[70, 60, 50, 40, 35, 30, 20, 10]),
                (50, &[50, 40, 35, 30, 20, 10]),
                (40, &[40, 35, 30, 20, 10]),
                (34, &[35, 30, 20, 10]),
                (30, &[30, 20, 10]),
                (10, &[10]),
            ],
        );
    }

    #[test]
    fn cursor_prev_after_rotation() {
        for insert in [[30, 20, 10], [10, 20, 30], [30, 10, 20], [10, 30, 20]] {
            lower_bound_test_cursor_prev(
                &insert,
                &[(5, &[10]), (15, &[20, 10]), (25, &[30, 20, 10]), (35, &[])],
            );
        }
    }

    #[test]
    fn cursor_prev_integer_bounds() {
        lower_bound_test_cursor_prev(
            &[i32::MIN, 0, i32::MAX],
            &[
                (i32::MIN, &[i32::MIN]),
                (-1, &[0, i32::MIN]),
                (0, &[0, i32::MIN]),
                (1, &[i32::MAX, 0, i32::MIN]),
                (i32::MAX, &[i32::MAX, 0, i32::MIN]),
            ],
        );
    }

    #[test]
    fn cursor_change_direction() {
        let mut tree = Avl::new();

        for i in [40, 20, 60, 10, 30, 50, 70] {
            assert_eq!(tree.insert(i), Ok(true));
        }

        let mut cursor = tree.lower_bound(&40);

        cursor.move_prev();
        assert_eq!(cursor.current(), Some(&30));
        cursor.move_next();
        assert_eq!(cursor.current(), Some(&40));
        cursor.move_next();
        assert_eq!(cursor.current(), Some(&50));
        cursor.move_prev();
        assert_eq!(cursor.current(), Some(&40));
        cursor.move_prev();
        assert_eq!(cursor.current(), Some(&30));
        cursor.move_prev();
        assert_eq!(cursor.current(), Some(&20));
        cursor.move_next();
        assert_eq!(cursor.current(), Some(&30));
    }

    #[test]
    fn cursor_remove_empty() {
        lower_bound_test_cursor_remove(&[], 0, &[]);
        lower_bound_test_cursor_remove(&[10, 20, 30], 31, &[]);
    }

    #[test]
    fn cursor_remove_leaf() {
        lower_bound_test_cursor_remove(&[20], 20, &[(20, None)]);
        lower_bound_test_cursor_remove(&[20, 10, 30], 10, &[(10, Some(20))]);
        lower_bound_test_cursor_remove(&[20, 10, 30], 30, &[(30, None)]);
    }

    #[test]
    fn cursor_remove_left_child() {
        lower_bound_test_cursor_remove(&[20, 10], 20, &[(20, None)]);
        lower_bound_test_cursor_remove(&[40, 20, 60, 10], 20, &[(20, Some(40))]);
        lower_bound_test_cursor_remove(&[40, 20, 60, 50], 60, &[(60, None)]);
    }

    #[test]
    fn cursor_remove_right_child() {
        lower_bound_test_cursor_remove(&[20, 30], 20, &[(20, Some(30))]);
        lower_bound_test_cursor_remove(&[40, 20, 60, 30], 20, &[(20, Some(30))]);
        lower_bound_test_cursor_remove(&[40, 20, 60, 70], 60, &[(60, Some(70))]);
    }

    #[test]
    fn cursor_remove_two_children() {
        lower_bound_test_cursor_remove(&[20, 10, 30], 20, &[(20, Some(30))]);
        lower_bound_test_cursor_remove(&[40, 20, 60, 10, 30, 50, 70], 20, &[(20, Some(30))]);
        lower_bound_test_cursor_remove(&[40, 20, 60, 10, 30, 50, 70], 60, &[(60, Some(70))]);
    }

    #[test]
    fn cursor_remove_deep_successor() {
        lower_bound_test_cursor_remove(&[40, 20, 70, 10, 30, 50, 80], 40, &[(40, Some(50))]);
    }

    #[test]
    fn cursor_remove_successor_right_child() {
        lower_bound_test_cursor_remove(&[20, 10, 30, 40], 20, &[(20, Some(30))]);
        lower_bound_test_cursor_remove(&[40, 20, 70, 10, 30, 50, 80, 60], 40, &[(40, Some(50))]);
    }

    #[test]
    fn cursor_remove_rotation() {
        lower_bound_test_cursor_remove(&[4, 2, 6, 1, 3], 6, &[(6, None)]);
        lower_bound_test_cursor_remove(&[4, 2, 6, 5, 7], 2, &[(2, Some(4))]);
        lower_bound_test_cursor_remove(&[5, 2, 7, 3], 7, &[(7, None)]);
        lower_bound_test_cursor_remove(&[3, 1, 6, 5], 1, &[(1, Some(3))]);
    }

    #[test]
    fn cursor_remove_all() {
        lower_bound_test_cursor_remove(
            &[4, 2, 6, 1, 3, 5, 7],
            1,
            &[
                (1, Some(2)),
                (2, Some(3)),
                (3, Some(4)),
                (4, Some(5)),
                (5, Some(6)),
                (6, Some(7)),
                (7, None),
            ],
        );
    }

    #[test]
    fn cursor_remove_suffix() {
        lower_bound_test_cursor_remove(
            &[40, 20, 60, 10, 30, 50, 70],
            45,
            &[(50, Some(60)), (60, Some(70)), (70, None)],
        );
    }

    #[test]
    fn cursor_remove_after_rotation() {
        for insert in [[30, 20, 10], [10, 20, 30], [30, 10, 20], [10, 30, 20]] {
            lower_bound_test_cursor_remove(&insert, 20, &[(20, Some(30))]);
        }
    }

    #[test]
    fn cursor_remove_change_direction() {
        let mut tree = Avl::new();

        for i in [40, 20, 60, 10, 30, 50, 70] {
            assert_eq!(tree.insert(i), Ok(true));
        }

        let mut cursor = tree.lower_bound_mut(&30);

        cursor.remove_current();
        assert_eq!(cursor.current, cursor.tree.lower_bound_internal(&40));
        assert_eq!(cursor.current(), Some(&40));
        cursor.move_prev();
        assert_eq!(cursor.current(), Some(&20));
        cursor.move_next();
        assert_eq!(cursor.current(), Some(&40));
        cursor.move_next();
        assert_eq!(cursor.current(), Some(&50));

        cursor.remove_current();
        assert_eq!(cursor.current, cursor.tree.lower_bound_internal(&60));
        assert_eq!(cursor.current(), Some(&60));
        cursor.move_prev();
        assert_eq!(cursor.current(), Some(&40));
        cursor.move_next();
        assert_eq!(cursor.current(), Some(&60));

        assert_eq!(tree.size, 5);
        assert_eq!(tree.contains(&30), false);
        assert_eq!(tree.contains(&50), false);
    }

    #[test]
    fn remove_preserves_nodes() {
        for step in (1..32).step_by(2) {
            for start in 0..32 {
                let mut tree = Avl::new();
                let mut nodes = [None; 32];

                for val in 0..32 {
                    assert_eq!(tree.insert(val), Ok(true));
                    nodes[val as usize] = tree.lower_bound_internal(&val);
                }

                for i in 0..32 {
                    let val = (start + i * step) % 32;

                    assert_eq!(tree.remove(&val), true);
                    nodes[val as usize] = None;
                    tree_check(&tree);

                    assert_eq!(tree.remove(&val), false);
                    assert_eq!(tree.size, 31 - i as usize);

                    for key in 0..32 {
                        let actual = tree
                            .lower_bound_internal(&key)
                            .filter(|node| unsafe { node.as_ref().value == key });

                        assert_eq!(actual, nodes[key as usize]);
                    }
                }

                assert_eq!(tree.root, None);
            }
        }
    }

    #[test]
    fn cursor_remove_drops_values() {
        use core::cell::Cell;
        use core::cmp::Ordering;

        struct Value<'a> {
            key: i32,
            drops: &'a Cell<usize>,
        }

        impl AvlNode for Value<'_> {}

        impl PartialEq for Value<'_> {
            fn eq(&self, other: &Self) -> bool {
                self.key == other.key
            }
        }

        impl Eq for Value<'_> {}

        impl PartialOrd for Value<'_> {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }

        impl Ord for Value<'_> {
            fn cmp(&self, other: &Self) -> Ordering {
                self.key.cmp(&other.key)
            }
        }

        impl Drop for Value<'_> {
            fn drop(&mut self) {
                self.drops.set(self.drops.get() + 1);
            }
        }

        let drops = Cell::new(0);
        let bound = Value {
            key: 0,
            drops: &drops,
        };

        {
            let mut tree = Avl::new();

            for key in [4, 2, 6, 1, 3, 5, 7] {
                let value = Value { key, drops: &drops };

                assert_eq!(tree.insert(value), Ok(true));
            }

            let mut cursor = tree.lower_bound_mut(&bound);

            for key in 1..=7 {
                assert_eq!(cursor.current().map(|value| value.key), Some(key));
                cursor.remove_current();

                assert_eq!(drops.get(), key as usize);
                tree_check(cursor.tree);
            }

            assert_eq!(cursor.current().map(|value| value.key), None);
            cursor.remove_current();
            assert_eq!(drops.get(), 7);
        }

        assert_eq!(drops.get(), 7);
    }
}
