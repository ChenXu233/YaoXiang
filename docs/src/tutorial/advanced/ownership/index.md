---
title: '所有权模型'
description: '移动、借用、共享与显式复制'
---

# 所有权模型

YaoXiang 用所有权管理内存：值默认随赋值和传参移动，需要临时访问时借出权限，需要多方共享时使用引用计数。内存由编译期规则管理，不需要垃圾回收器。

## 移动（Move）

赋值、传参和返回默认转移所有权：

```yaoxiang
Point: Type = { x: Float, y: Float }

p = Point(x=1.0, y=2.0)
p2 = p

print(p2.x)    // 1.0
```

赋值之后，`p` 的值已经转移到 `p2`，继续读取 `p` 会得到“使用已移动的值”错误。

## 借用（`&T` / `&mut T`）

只读访问声明为 `&T`，可变访问声明为 `&mut T`：

```yaoxiang
Point: Type = { x: Float, y: Float }

Point.show: (self: &Point) -> String = {
    f"({self.x}, {self.y})"
}

Point.shift: (self: &mut Point, dx: Float) -> Void = {
    self.x = self.x + dx
}

mut p = Point(x=1.0, y=2.0)
print(p.show())
p.shift(1.0)
print(p.show())
```

`&T` 是可复制的只读引用，多个只读借用可以同时存在。`&mut T`
是独占读写引用。编译器根据参数类型自动借用；需要传递引用时，只传递访问数据所需的位置。

```yaoxiang
use std.list

data = [1, 2, 3, 4, 5]

print(list.len(data))    // 5
print(data)              // 调用后 data 仍然可用
```

## 共享（`ref`）

需要在多个位置同时持有一个值时，用 `ref`
创建共享引用。编译器按使用范围选择单线程引用计数（Rc）或原子引用计数（Arc）：

```yaoxiang
data = [1, 2, 3, 4, 5]
shared = ref data
```

函数可以接受 `ref` 类型的参数，在多个位置共享同一份数据。

## 显式复制

需要独立副本时，显式创建新值。列表可以用 `std.list.concat` 复制：

```yaoxiang
use std.list

original = [1, 2, 3]
backup = list.concat(original, [])

print(original)    // [1, 2, 3]
print(backup)      // [1, 2, 3]
```

`backup` 是新建的列表。复制操作在代码中明确写出，成本也容易看清。

## 没有生命周期标注

编译器推导借用来源与最后一次使用，无需在代码中写生命周期参数。使用返回的借用时，原所有者仍须存活。

## 无垃圾回收

内存由所有权关系管理：

- 值的所有权转移后，旧绑定不再使用该值；
- `&T`、`&mut T` 只借出访问权限，被借值仍由原所有者管理；
- `ref` 共享值在引用计数归零时释放；
- 栈上的值随作用域结束释放。

## 小结

| 操作     | 写法                  | 说明                 |
| -------- | --------------------- | -------------------- |
| 移动     | `p2 = p`              | 默认语义，所有权转移 |
| 只读借用 | `self: &Point`        | 可复制的只读引用     |
| 可变借用 | `self: &mut Point`    | 独占读写引用         |
| 共享     | `shared = ref data`   | 引用计数，多方持有   |
| 复制     | `list.concat(xs, [])` | 显式创建独立值       |

回到[教程首页](../../index.md)，或查阅[语言规范](../../../reference/language-spec/index.md)。
