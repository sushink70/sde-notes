impl Solution {
    pub fn unique_paths(m: i32, n: i32) -> i32 {
        let m = m as usize;
        let n = n as usize;

        let mut dp = vec![vec![0; n]; m];

        dp[0][0]
    }
}

fn main() {
    println!("Hello, world!");

    let result = Solution::unique_paths(3, 7);

    println!("{}", result);

}
